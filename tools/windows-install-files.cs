using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using Microsoft.Win32;

internal static class CairnInstallFiles
{
#if INSTALL_FIXTURE
    private const string RegistryRoot = @"Software\CairnInstallerFixture\Uninstall";
#else
    private const string RegistryRoot = @"Software\Microsoft\Windows\CurrentVersion\Uninstall";
#endif
    private const string RollbackFolder = ".cairn-setup-rollback";
    private static readonly Regex BuildId = new Regex(@"\A[a-f0-9]{16}\z");
    private static readonly Regex Edition = new Regex(@"\A[0-9]{1,9}\.[0-9]{1,9}\.[0-9]{1,9}\z");
    private static readonly string[] Products = {
        "cairn-wallet-desktop.exe", "cairn-node-desktop.exe", "cairn-miner-desktop.exe",
        "cairn.exe", "cairn-node.exe", "cairn-wallet.exe", "cairn-miner.exe"
    };
    private static readonly string[] Managed = Products.Concat(new[] {
        "LICENSE", "README.md", "SHA256SUMS", "Uninstall.exe", "Cairn.setup.ini", "Cairn.build"
    }).ToArray();

    private sealed class Installation
    {
        internal string Directory;
        internal string Build;
        internal string Registration;
        internal string ShortcutVersion;
        internal Version Version;
        internal int Mask;
    }

    private static int Main(string[] args)
    {
        if (args.Length != 1)
            return 30;
        using (var gate = new Mutex(false, @"Local\Cairn.InstallFiles"))
        {
            try
            {
                if (!gate.WaitOne(10000))
                    return 31;
            }
            catch (AbandonedMutexException) { }
            try
            {
                string destination = CheckDirectory(Environment.GetEnvironmentVariable("CAIRN_INSTALL_PATH"));
                if (args[0] == "inspect")
                {
                    Inspect(destination);
                    return 0;
                }
                if (args[0] == "commit")
                {
                    Commit(destination, CheckDirectory(Environment.GetEnvironmentVariable("CAIRN_INSTALL_STAGE")));
                    return 0;
                }
                if (args[0] == "uninstall")
                    return CheckUninstall(destination);
                if (args[0] == "shortcuts")
                {
                    UpdateShortcuts(destination);
                    return 0;
                }
                return 30;
            }
            catch (Exception error)
            {
                Console.WriteLine(error.GetType().Name + " (0x" + error.HResult.ToString("x8") + ")");
                return 30;
            }
            finally { gate.ReleaseMutex(); }
        }
    }

    private static string CheckDirectory(string path)
    {
        if (String.IsNullOrEmpty(path) || path.Length < 4 || path[1] != ':' || path[2] != '\\' ||
            path.IndexOfAny(new[] { '\r', '\n', '"' }) >= 0)
            throw new InvalidDataException("Expected an absolute local installation directory");
        string full = Path.GetFullPath(path).TrimEnd('\\');
        if (full.Length <= 3 || full.Substring(2).Contains(":"))
            throw new InvalidDataException("Invalid installation directory");
        for (var directory = new DirectoryInfo(full); directory != null; directory = directory.Parent)
        {
            FileAttributes? attributes = Attributes(directory.FullName);
            if (attributes.HasValue &&
                (attributes.Value & (FileAttributes.Directory | FileAttributes.ReparsePoint)) != FileAttributes.Directory)
                throw new InvalidDataException("Installation directory is not a regular directory");
        }
        return full;
    }

    private static FileAttributes? Attributes(string path)
    {
        try { return File.GetAttributes(path); }
        catch (FileNotFoundException) { return null; }
        catch (DirectoryNotFoundException) { return null; }
    }

    private static bool RegularFile(string path)
    {
        FileAttributes? attributes = Attributes(path);
        if (!attributes.HasValue)
            return false;
        if ((attributes.Value & (FileAttributes.Directory | FileAttributes.ReparsePoint)) != 0)
            throw new InvalidDataException("A setup file is not a regular file");
        return true;
    }

    private static string ReadSmall(string path, int maximum)
    {
        using (var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read))
        {
            if (file.Length > maximum)
                throw new InvalidDataException("Setup metadata exceeds its limit");
            using (var reader = new StreamReader(file, Encoding.UTF8))
                return reader.ReadToEnd();
        }
    }

    private static Installation ReadInstallation(string root, string legacyKey, string legacyVersion, bool removing = false)
    {
        string marker = Path.Combine(root, "Cairn.build");
        string manifest = Path.Combine(root, "SHA256SUMS");
        if (!RegularFile(Path.Combine(root, "Uninstall.exe")))
            return null;
        string build = ReadBuild(marker, manifest);
        if (build == null)
            return null;

        string metadata = Path.Combine(root, "Cairn.setup.ini");
        string key = legacyKey;
        string version = legacyVersion;
        string shortcutVersion = legacyVersion;
        if (RegularFile(metadata))
        {
            string[] lines = ReadSmall(metadata, 512).Split(new[] { "\r\n", "\n" }, StringSplitOptions.RemoveEmptyEntries);
            if (lines.Length != 4 || lines[0] != "[Install]" || !lines[1].StartsWith("Registration=", StringComparison.Ordinal) ||
                !lines[2].StartsWith("ShortcutVersion=", StringComparison.Ordinal) || !lines[3].StartsWith("Version=", StringComparison.Ordinal))
                return null;
            key = lines[1].Substring("Registration=".Length);
            shortcutVersion = lines[2].Substring("ShortcutVersion=".Length);
            version = lines[3].Substring("Version=".Length);
            if (legacyKey != null && key != legacyKey)
                return null;
        }
        else if (key != build)
        {
            return null;
        }
        if (key == null || !BuildId.IsMatch(key) || version == null || !Edition.IsMatch(version) ||
            shortcutVersion == null || !Edition.IsMatch(shortcutVersion))
            return null;

        int mask = 0;
        for (int i = 0; i < Products.Length; i++)
        {
            if (RegularFile(Path.Combine(root, Products[i])))
                mask |= 1 << i;
        }
        int cli = mask >> 3;
        if (!removing && (mask == 0 || (cli != 0 && cli != 15)))
            return null;
        return new Installation {
            Directory = root, Build = build, Registration = key, ShortcutVersion = shortcutVersion,
            Version = Version.Parse(version), Mask = (mask & 7) | (cli == 0 ? 0 : 8)
        };
    }

    private static string ReadBuild(string marker, string manifest)
    {
        if (!RegularFile(marker) || !RegularFile(manifest))
            return null;
        string build = ReadSmall(marker, 64);
        using (var file = File.OpenRead(manifest))
        using (var hash = SHA256.Create())
        {
            if (file.Length > 8192 || !BuildId.IsMatch(build) ||
                BitConverter.ToString(hash.ComputeHash(file), 0, 8).Replace("-", "").ToLowerInvariant() != build)
                return null;
        }
        return build;
    }

    private static Installation FindInstallation(string destination, bool automatic, bool integrated)
    {
        Installation chosen = null;
        if (integrated)
        {
            using (RegistryKey registry = Registry.CurrentUser.OpenSubKey(RegistryRoot))
            {
                if (registry != null)
                {
                    foreach (string subkey in registry.GetSubKeyNames())
                    {
                        if (!subkey.StartsWith("Cairn-", StringComparison.Ordinal) || !BuildId.IsMatch(subkey.Substring(6)))
                            continue;
                        using (RegistryKey entry = registry.OpenSubKey(subkey))
                        {
                            if (entry == null)
                                continue;
                            string registered = entry.GetValue("InstallLocation") as string;
                            if (String.IsNullOrEmpty(registered) ||
                                (!automatic && !String.Equals(registered.TrimEnd('\\'), destination, StringComparison.OrdinalIgnoreCase)))
                                continue;
                            Installation candidate;
                            try
                            {
                                string root = CheckDirectory(registered);
                                Recover(root);
                                candidate = ReadInstallation(root, subkey.Substring(6), entry.GetValue("DisplayVersion") as string);
                            }
                            catch (ArgumentException)
                            {
                                if (!automatic) throw;
                                continue;
                            }
                            if (candidate != null && (chosen == null || candidate.Version > chosen.Version ||
                                (candidate.Version == chosen.Version &&
                                StringComparer.OrdinalIgnoreCase.Compare(candidate.Directory, chosen.Directory) < 0)))
                                chosen = candidate;
                        }
                    }
                }
            }
        }
        if (chosen != null)
            return chosen;
        Recover(destination);
        return ReadInstallation(destination, null, null);
    }

    private static void Inspect(string destination)
    {
        bool integrated = Environment.GetEnvironmentVariable("CAIRN_INSTALL_INTEGRATION") == "1";
        bool automatic = Environment.GetEnvironmentVariable("CAIRN_INSTALL_AUTOMATIC") == "1";
        Installation installed = FindInstallation(destination, automatic, integrated);
        string result = Environment.GetEnvironmentVariable("CAIRN_INSTALL_RESULT");
        if (installed == null)
        {
            string state = Attributes(destination).HasValue ? "Occupied" : "New";
            File.WriteAllText(result, "[Target]\r\nState=" + state + "\r\n", Encoding.Unicode);
            return;
        }
        WriteResult(installed, result);
    }

    private static void WriteResult(Installation installed, string result)
    {
        bool menu = HasShortcut(installed, false);
        bool desktop = HasShortcut(installed, true);
        string[] fields = {
            "[Target]", "State=Installed", "Path=" + installed.Directory, "Build=" + installed.Build,
            "Registration=" + installed.Registration, "ShortcutVersion=" + installed.ShortcutVersion,
            "Version=" + installed.Version, "Mask=" + installed.Mask.ToString(CultureInfo.InvariantCulture),
            "Menu=" + (menu ? "1" : "0"), "Desktop=" + (desktop ? "1" : "0")
        };
        File.WriteAllText(result, String.Join("\r\n", fields) + "\r\n", Encoding.Unicode);
    }

    private static int CheckUninstall(string destination)
    {
        Recover(destination);
        Installation installed = ReadInstallation(destination, null, null, true);
        if (installed == null || installed.Build != Environment.GetEnvironmentVariable("CAIRN_INSTALL_EXPECTED_BUILD"))
            return 30;
        try { ExistingFiles(destination); }
        catch (IOException) { return 32; }
        catch (UnauthorizedAccessException) { return 32; }
        WriteResult(installed, Environment.GetEnvironmentVariable("CAIRN_INSTALL_RESULT"));
        return 0;
    }

    private static readonly string[] Apps = { "Wallet", "Node", "Miner" };

    private static string LinkPath(bool desktop, string app, string version, string registration)
    {
        string location = Environment.GetFolderPath(desktop
            ? Environment.SpecialFolder.DesktopDirectory : Environment.SpecialFolder.Programs);
#if INSTALL_FIXTURE
        location = Path.Combine(location, "Cairn Setup Fixture");
#endif
        if (registration != null)
        {
            string group = "Cairn " + version + " (" + registration + ")";
            return desktop ? Path.Combine(location, group + " " + app + ".lnk")
                : Path.Combine(location, group, "Cairn " + app + ".lnk");
        }
        if (!desktop)
            location = Path.Combine(location, "Cairn");
        return Path.Combine(location, "Cairn " + app + " " + version + ".lnk");
    }

    private static bool OwnsLink(string path, string target)
    {
        if (!RegularFile(path))
            return false;
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
        string actual = shell.CreateShortcut(path).TargetPath;
        return String.Equals(actual, target, StringComparison.OrdinalIgnoreCase);
    }

    private static bool HasShortcut(Installation installed, bool desktop)
    {
        for (int i = 0; i < Apps.Length; i++)
        {
            string target = Path.Combine(installed.Directory, Products[i]);
            if (OwnsLink(LinkPath(desktop, Apps[i], installed.ShortcutVersion, null), target) ||
                OwnsLink(LinkPath(desktop, Apps[i], installed.ShortcutVersion, installed.Registration), target))
                return true;
        }
        return false;
    }

    private static bool Enabled(bool desktop)
    {
        return Environment.GetEnvironmentVariable(
            desktop ? "CAIRN_SETUP_DESKTOP" : "CAIRN_SETUP_MENU") == "1";
    }

    // Check before replacing any files. A different installation may already use this version.
    private static void CheckShortcutDestinations(string root, Installation next)
    {
        if (Environment.GetEnvironmentVariable("CAIRN_INSTALL_INTEGRATION") != "1")
            return;
        foreach (bool desktop in new[] { false, true })
        {
            if (!Enabled(desktop))
                continue;
            for (int i = 0; i < Apps.Length; i++)
            {
                if ((next.Mask & (1 << i)) == 0)
                    continue;
                string link = LinkPath(desktop, Apps[i], next.ShortcutVersion, null);
                if (RegularFile(link) && !OwnsLink(link, Path.Combine(root, Products[i])))
                    throw new IOException("A different installation owns this shortcut");
            }
        }
    }

    private static void UpdateShortcuts(string root)
    {
        Installation installed = ReadInstallation(root, null, null, true);
        if (installed == null)
            throw new InvalidDataException("Unrecognized installation");
        string previous = Environment.GetEnvironmentVariable("CAIRN_INSTALL_OLD_LINK_VERSION");
        if (!String.IsNullOrEmpty(previous) && !Edition.IsMatch(previous))
            throw new InvalidDataException("Invalid previous shortcut version");
        bool removing = Environment.GetEnvironmentVariable("CAIRN_INSTALL_REMOVE_LINKS") == "1";
        string current = installed.ShortcutVersion;
        foreach (bool desktop in new[] { false, true })
        {
            bool enabled = !removing && Enabled(desktop);
            for (int i = 0; i < Apps.Length; i++)
            {
                string target = Path.Combine(root, Products[i]);
                string link = LinkPath(desktop, Apps[i], current, null);
                bool keep = enabled && (installed.Mask & (1 << i)) != 0;
                if (keep)
                {
                    if (RegularFile(link) && !OwnsLink(link, target))
                        throw new IOException("A different installation owns this shortcut");
                    Directory.CreateDirectory(Path.GetDirectoryName(link));
                    dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
                    dynamic shortcut = shell.CreateShortcut(link);
                    shortcut.TargetPath = target;
                    shortcut.WorkingDirectory = root;
                    shortcut.Save();
                }
                else if (OwnsLink(link, target))
                    File.Delete(link);
                if (String.IsNullOrEmpty(previous))
                    continue;
                string legacy = LinkPath(desktop, Apps[i], previous, installed.Registration);
                if (OwnsLink(legacy, target))
                    File.Delete(legacy);
                string old = LinkPath(desktop, Apps[i], previous, null);
                if (previous != current && OwnsLink(old, target))
                    File.Delete(old);
            }
            if (!desktop && !String.IsNullOrEmpty(previous))
            {
                string group = Path.GetDirectoryName(LinkPath(false, Apps[0], previous, installed.Registration));
                if (Directory.Exists(group) && !Directory.EnumerateFileSystemEntries(group).Any())
                    Directory.Delete(group);
            }
        }
    }

    private static void Commit(string root, string stage)
    {
        Installation next = ReadInstallation(stage, null, null);
        if (next == null)
            throw new InvalidDataException("Missing staged installation");
        CheckShortcutDestinations(root, next);
        Recover(root);
        if (!Attributes(root).HasValue)
        {
            if (!String.IsNullOrEmpty(Environment.GetEnvironmentVariable("CAIRN_INSTALL_PREVIOUS")))
                throw new IOException("The existing installation moved");
            Directory.Move(stage, root);
            return;
        }

        string previous = Environment.GetEnvironmentVariable("CAIRN_INSTALL_PREVIOUS");
        // NSIS sets the legacy registry values from our fresh inspection. The marker is checked
        // again here so that a concurrently replaced folder cannot be mistaken for that installation.
        string expectedVersion = Environment.GetEnvironmentVariable("CAIRN_INSTALL_PREVIOUS_VERSION");
        Installation old = ReadInstallation(root, next.Registration, expectedVersion);
        if (old == null || old.Build != previous || !Edition.IsMatch(expectedVersion ?? "") ||
            old.Version != Version.Parse(expectedVersion) || old.Version > next.Version)
            throw new IOException("The existing Cairn installation changed or is newer");

        List<string> originals = ExistingFiles(root);
        string rollback = Path.Combine(root, RollbackFolder);
        Directory.CreateDirectory(rollback);
        string journal = Path.Combine(rollback, "pending");
        string temporary = Path.Combine(rollback, "plan");
        using (var file = new FileStream(temporary, FileMode.CreateNew, FileAccess.Write, FileShare.None))
        {
            byte[] plan = Encoding.ASCII.GetBytes(String.Join("\n", originals));
            file.Write(plan, 0, plan.Length);
            file.Flush(true);
        }
        File.Move(temporary, journal);
        try
        {
            foreach (string name in originals)
                File.Move(Path.Combine(root, name), Path.Combine(rollback, name));
            foreach (string name in Managed)
            {
                string source = Path.Combine(stage, name);
                if (RegularFile(source))
                    File.Move(source, Path.Combine(root, name));
            }
            File.Move(journal, Path.Combine(rollback, "committed"));
        }
        catch
        {
            Recover(root);
            throw;
        }
        // A committed journal is safe to clean on the next run if a handle briefly keeps it open.
        try { Recover(root); }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
    }

    private static List<string> ExistingFiles(string root)
    {
        var originals = new List<string>();
        foreach (string name in Managed)
        {
            string path = Path.Combine(root, name);
            if (!RegularFile(path))
                continue;
            // Catch sharing violations before moving anything. Recovery covers races after this check.
            using (File.Open(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None)) { }
            originals.Add(name);
        }
        return originals;
    }

    private static void Recover(string root)
    {
        string rollback = Path.Combine(root, RollbackFolder);
        if (!Attributes(rollback).HasValue)
            return;
        CheckDirectory(rollback);
        string pending = Path.Combine(rollback, "pending");
        string committed = Path.Combine(rollback, "committed");
        string plan = Path.Combine(rollback, "plan");
        bool ready = RegularFile(pending);
        bool done = RegularFile(committed);
        if (ready && done)
            throw new InvalidDataException("Conflicting setup recovery records");
        if (ready)
        {
            string[] originals = ReadSmall(pending, 512).Split('\n');
            if (!originals.Contains("Cairn.build") || !originals.Contains("Uninstall.exe") ||
                originals.Distinct(StringComparer.Ordinal).Count() != originals.Length ||
                originals.Any(name => !Managed.Contains(name)))
                throw new InvalidDataException("Invalid setup recovery record");
            string marker = PreviousFile(root, rollback, "Cairn.build");
            string manifest = PreviousFile(root, rollback, "SHA256SUMS");
            if (ReadBuild(marker, manifest) == null)
                throw new InvalidDataException("Unrecognized installation in setup recovery");
            foreach (string name in Managed)
            {
                string saved = Path.Combine(rollback, name);
                string target = Path.Combine(root, name);
                bool present = RegularFile(target);
                if (!originals.Contains(name))
                {
                    if (present)
                        File.Delete(target);
                }
                else if (RegularFile(saved))
                {
                    if (present)
                        File.Replace(saved, target, null);
                    else
                        File.Move(saved, target);
                }
            }
            // Keep the journal until every replacement is restored. Recovery is rerunnable.
            File.Delete(pending);
        }
        foreach (string name in Managed)
        {
            string saved = Path.Combine(rollback, name);
            if (RegularFile(saved))
            {
                if (!done)
                    throw new InvalidDataException("Unrecognized setup recovery files");
                File.Delete(saved);
            }
        }
        if (RegularFile(plan))
            File.Delete(plan);
        if (done)
            File.Delete(committed);
        Directory.Delete(rollback);
    }

    private static string PreviousFile(string root, string rollback, string name)
    {
        string saved = Path.Combine(rollback, name);
        return RegularFile(saved) ? saved : Path.Combine(root, name);
    }
}
