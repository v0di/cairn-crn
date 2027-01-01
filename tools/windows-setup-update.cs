using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;

internal static class CairnSetupUpdate
{
    private const string Releases = "https://github.com/v0di/cairn-crn/releases/download/";
    private const string Latest = "https://api.github.com/repos/v0di/cairn-crn/releases/latest";
    private static readonly Regex Stable = new Regex(@"\Av((?:0|[1-9][0-9]{0,8})\.(?:0|[1-9][0-9]{0,8})\.(?:0|[1-9][0-9]{0,8}))\z");
    private static readonly Regex Digest = new Regex(@"\Asha256:([a-f0-9]{64})\z");

    private sealed class Update
    {
        internal string Edition;
        internal Uri Url;
        internal long Size;
        internal string Sha256;
    }

    private static int Main(string[] args)
    {
        try
        {
            if (args.Length == 2 && args[0] == "--test-release")
                return ParseRelease(Console.In.ReadToEnd(), Version.Parse(args[1])) == null ? 0 : 10;
            if (args.Length == 2 && args[0] == "--test-file")
            {
                using (var file = File.OpenRead(args[1]))
                    return Verify(file, Console.ReadLine()) ? 0 : 30;
            }
            if (args.Length != 1)
                return 30;

            Version current = Version.Parse(args[0]);
            ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
            string release;
            try
            {
                using (var buffer = new MemoryStream())
                {
                    CopyHttps(new Uri(Latest), new[] { "api.github.com" }, buffer, 1024 * 1024, false, 5000);
                    release = Encoding.UTF8.GetString(buffer.ToArray());
                }
            }
            catch (WebException)
            {
                return 20;
            }
            catch (IOException)
            {
                return 20;
            }

            Update update = ParseRelease(release, current);
            if (update == null)
                return 0;

            string installArgs = ReadInstallArguments();
            string scratch = Path.GetFullPath(Environment.GetEnvironmentVariable("CAIRN_SETUP_SCRATCH"));
            string download = Path.Combine(scratch, "Cairn-next.exe");
            using (var output = new FileStream(download, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            {
                CopyHttps(update.Url, new[] { "github.com", "release-assets.githubusercontent.com",
                    "objects.githubusercontent.com" }, output, update.Size, true, 90000);
                output.Flush(true);
            }

            using (var input = new FileStream(download, FileMode.Open, FileAccess.Read, FileShare.Read))
            {
                if (input.Length != update.Size || !Verify(input, update.Sha256))
                    return 30;
                var start = new ProcessStartInfo(download, installArgs);
                start.UseShellExecute = false;
                using (var child = Process.Start(start))
                {
                    if (!child.WaitForExit(90000))
                    {
                        child.Kill();
                        child.WaitForExit();
                        return 30;
                    }
                    if (child.ExitCode != 0)
                        return 30;
                    Console.WriteLine(update.Edition);
                    return 10;
                }
            }
        }
        catch (Exception)
        {
            return 30;
        }
    }

    private static string ReadInstallArguments()
    {
        string mask = Environment.GetEnvironmentVariable("CAIRN_SETUP_MASK");
        if (mask == null || !Regex.IsMatch(mask, @"\A(?:[1-9]|1[0-5])\z"))
            throw new InvalidDataException("Invalid component selection");
        string result = "/S /NOUPDATE /COMPONENTS=" + mask;
        if (!ReadFlag("CAIRN_SETUP_MENU")) result += " /NOSTARTMENU";
        if (ReadFlag("CAIRN_SETUP_DESKTOP")) result += " /DESKTOPSHORTCUT";
        else result += " /NODESKTOPSHORTCUT";
        if (!ReadFlag("CAIRN_SETUP_INTEGRATION")) result += " /NOINTEGRATION";
        string destination = Environment.GetEnvironmentVariable("CAIRN_SETUP_DESTINATION");
        if (!String.IsNullOrEmpty(destination))
        {
            if (destination.IndexOfAny(new[] { '"', '\r', '\n' }) >= 0 || !Path.IsPathRooted(destination))
                throw new InvalidDataException("Invalid setup directory");
            // NSIS requires /D= to be the final argument, without quotes even when the path has spaces.
            result += " /D=" + destination;
        }
        return result;
    }

    private static bool ReadFlag(string name)
    {
        string value = Environment.GetEnvironmentVariable(name);
        if (value != "0" && value != "1")
            throw new InvalidDataException("Invalid setup option");
        return value == "1";
    }

    private static Update ParseRelease(string json, Version current)
    {
        var parser = new JavaScriptSerializer { MaxJsonLength = 1024 * 1024, RecursionLimit = 24 };
        var release = (Dictionary<string, object>)parser.DeserializeObject(json);
        if (!(release["draft"] is bool) || (bool)release["draft"] ||
            !(release["prerelease"] is bool) || (bool)release["prerelease"])
            throw new InvalidDataException("The release is not stable");
        string tag = (string)release["tag_name"];
        Match version = Stable.Match(tag);
        if (!version.Success)
            throw new InvalidDataException("Invalid stable release tag");
        string edition = version.Groups[1].Value;
        if (Version.Parse(edition) <= current)
            return null;

        const string name = "Cairn-Windows-Setup.exe";
        string legacyName = "Cairn-" + edition + "-windows-x64-unsigned-setup.exe";
        Update update = null;
        foreach (object item in (object[])release["assets"])
        {
            var asset = (Dictionary<string, object>)item;
            string attachment = (string)asset["name"];
            if (attachment != name && attachment != legacyName)
                continue;
            string url = Releases + tag + "/" + attachment;
            object size = asset["size"];
            Match digest = Digest.Match(asset["digest"] as string ?? "");
            if (!(size is int) || (int)size < 1 || (int)size > 128L * 1024 * 1024 ||
                !digest.Success || (string)asset["state"] != "uploaded" ||
                (string)asset["browser_download_url"] != url || update != null)
                throw new InvalidDataException("Unverified Windows release attachment");
            update = new Update { Edition = edition, Url = new Uri(url), Size = (int)size, Sha256 = digest.Groups[1].Value };
        }
        if (update == null)
            throw new InvalidDataException("Windows release attachment missing");
        return update;
    }

    private static bool Verify(Stream file, string expected)
    {
        using (var hash = SHA256.Create())
        {
            string actual = BitConverter.ToString(hash.ComputeHash(file)).Replace("-", "").ToLowerInvariant();
            return String.Equals(expected, actual, StringComparison.Ordinal);
        }
    }

    private static void CopyHttps(Uri url, string[] allowedHosts, Stream target, long size, bool exact, int timeout)
    {
        var clock = Stopwatch.StartNew();
        var buffer = new byte[65536];
        for (int redirect = 0; redirect < 5; redirect++)
        {
            if (url.Scheme != "https" || url.Port != 443 || url.UserInfo.Length != 0 ||
                Array.IndexOf(allowedHosts, url.Host) < 0)
                throw new InvalidDataException("Unexpected release host");
            var request = (HttpWebRequest)WebRequest.Create(url);
            request.AllowAutoRedirect = false;
            request.UserAgent = "Cairn-Windows-Setup";
            request.Timeout = Remaining(clock, timeout);
            request.ReadWriteTimeout = request.Timeout;
            using (var response = (HttpWebResponse)request.GetResponse())
            {
                int status = (int)response.StatusCode;
                if (status == 301 || status == 302 || status == 303 || status == 307 || status == 308)
                {
                    url = new Uri(url, response.Headers["Location"]);
                    continue;
                }
                if (status != 200 || response.ContentLength > size ||
                    (exact && response.ContentLength >= 0 && response.ContentLength != size))
                    throw new InvalidDataException("Invalid release length or HTTP status");
                using (Stream source = response.GetResponseStream())
                {
                    while (true)
                    {
                        int remaining = Remaining(clock, timeout);
                        if (source.CanTimeout) source.ReadTimeout = remaining;
                        int read = source.Read(buffer, 0, buffer.Length);
                        if (read == 0) break;
                        if (target.Length + read > size)
                            throw new InvalidDataException("Release data exceeds size limit");
                        target.Write(buffer, 0, read);
                    }
                }
                if (exact && target.Length != size)
                    throw new InvalidDataException("Truncated release installer");
                return;
            }
        }
        throw new InvalidDataException("Too many redirects");
    }

    private static int Remaining(Stopwatch clock, int timeout)
    {
        long remaining = timeout - clock.ElapsedMilliseconds;
        if (remaining <= 0)
            throw new IOException("Release request timed out");
        return (int)remaining;
    }
}
