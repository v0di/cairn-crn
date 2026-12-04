use cairn::release::{Manifest, OfflineSigner, Platform, TrustedRoot, artifact_digest};
use cairn::release_policy::ReleasePolicy;
use slh_dsa::{Shake256s, Signature, VerifyingKey};
use zeroize::Zeroizing;

#[test]
fn nist_acvp_slh_dsa_signature_verification() {
    let mut valid_cases = 0;
    let mut invalid_cases = 0;
    for row in include_str!("vectors/slhdsa-shake256s-verify.txt").lines() {
        let fields: Vec<_> = row.split('|').collect();
        let [id, public, message, context, sig, expected] = fields[..] else {
            panic!("bad SLH-DSA vector");
        };
        let public = hex::decode(public).unwrap();
        let signature = hex::decode(sig).unwrap();
        let key = VerifyingKey::<Shake256s>::try_from(public.as_slice()).unwrap();
        let valid = Signature::try_from(signature.as_slice()).is_ok_and(|signature| {
            key.try_verify_with_context(
                &hex::decode(message).unwrap(),
                &hex::decode(context).unwrap(),
                &signature,
            )
            .is_ok()
        });
        assert_eq!(
            valid,
            expected.parse::<bool>().unwrap(),
            "ACVP SLH-DSA signature {id}"
        );
        if valid {
            valid_cases += 1;
        } else {
            invalid_cases += 1;
        }
    }
    assert_eq!(valid_cases + invalid_cases, 14);
    assert!(valid_cases > 0 && invalid_cases > 0);
}

#[test]
fn signed_manifest_checks_artifact_policy_and_trust_root() {
    let signer = OfflineSigner::from_entropy(Zeroizing::new([0x63; 96]));
    let artifact = b"Synthetic local Cairn test artifact";
    let metadata = Manifest {
        root_version: 2,
        sequence: 8,
        issued: 100,
        expires: 200,
        platform: Platform::WindowsX86_64,
        version: "1.0.0-rc.1".to_owned(),
        filename: "Cairn.exe".to_owned(),
        length: artifact.len() as u64,
        digest: artifact_digest(artifact.as_slice(), artifact.len() as u64).unwrap(),
    };
    let encoded = metadata.encode().unwrap();
    let signature = signer.sign(&metadata).unwrap();
    let policy = TrustedRoot {
        public_key: signer.public_key(),
        version: 2,
        minimum_sequence: 8,
    };
    let manifest = policy
        .verify(&encoded, &signature, Platform::WindowsX86_64, 150)
        .unwrap();
    assert_eq!(manifest, metadata);
    assert!(
        manifest
            .verify_artifact("Cairn.exe", artifact.as_slice())
            .is_ok()
    );
    assert!(
        manifest
            .verify_artifact("Other.exe", artifact.as_slice())
            .is_err()
    );
    assert!(
        manifest
            .verify_artifact("Cairn.exe", &artifact[..artifact.len() - 1])
            .is_err()
    );
    let mut altered = *artifact;
    altered[0] ^= 1;
    assert!(
        manifest
            .verify_artifact("Cairn.exe", altered.as_slice())
            .is_err()
    );
    assert!(
        policy
            .verify(&encoded, &signature, Platform::LinuxX86_64, 150)
            .is_err()
    );
    assert!(
        policy
            .verify(&encoded, &signature, Platform::WindowsX86_64, 200)
            .is_err()
    );
    assert!(
        policy
            .verify(&encoded, &[], Platform::WindowsX86_64, 150)
            .is_err()
    );
    let mut changed = encoded.clone();
    *changed.last_mut().unwrap() ^= 1;
    assert!(
        policy
            .verify(&changed, &signature, Platform::WindowsX86_64, 150)
            .is_err()
    );
    let policy = TrustedRoot {
        minimum_sequence: 9,
        ..policy
    };
    assert_eq!(
        policy.verify(&encoded, &signature, Platform::WindowsX86_64, 150),
        Err("release-rollback")
    );
    let wrong_root = TrustedRoot {
        public_key: [0; 64],
        minimum_sequence: 8,
        ..policy
    };
    assert_eq!(
        wrong_root.verify(&encoded, &signature, Platform::WindowsX86_64, 150),
        Err("release-signature-invalid")
    );

    let mut suffix = [0; 16];
    getrandom::getrandom(&mut suffix).unwrap();
    let profile =
        std::env::temp_dir().join(format!("cairn-release-policy-{}", hex::encode(suffix)));
    std::fs::create_dir(&profile).unwrap();
    let policy_file = profile.join("release.policy");
    let payload = profile.join(&metadata.filename);
    std::fs::write(&payload, artifact).unwrap();
    let root = TrustedRoot {
        minimum_sequence: 1,
        ..wrong_root
    };
    let root = TrustedRoot {
        public_key: signer.public_key(),
        ..root
    };
    let platform = Platform::WindowsX86_64;
    assert!(
        ReleasePolicy::accept(&policy_file, &encoded, &signature, &payload, platform, 150).is_err()
    );
    ReleasePolicy::initialize(&policy_file, root, platform).unwrap();
    let init = std::fs::read(&policy_file).unwrap();
    assert!(ReleasePolicy::initialize(&policy_file, root, platform).is_err());
    std::fs::write(&payload, altered).unwrap();
    assert!(
        ReleasePolicy::accept(&policy_file, &encoded, &signature, &payload, platform, 150).is_err()
    );
    assert_eq!(std::fs::read(&policy_file).unwrap(), init);
    std::fs::write(&payload, artifact).unwrap();
    assert_eq!(
        ReleasePolicy::accept(&policy_file, &encoded, &signature, &payload, platform, 150).unwrap(),
        metadata
    );
    let committed = std::fs::read(&policy_file).unwrap();
    assert_ne!(init, committed);
    assert!(
        ReleasePolicy::accept(&policy_file, &encoded, &signature, &payload, platform, 150).is_ok()
    );
    let older = Manifest {
        sequence: 7,
        ..metadata.clone()
    };
    let error = ReleasePolicy::accept(
        &policy_file,
        &older.encode().unwrap(),
        &signer.sign(&older).unwrap(),
        &payload,
        platform,
        150,
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "release-rollback");
    let conflicting = Manifest {
        version: "1.0.0".into(),
        ..metadata
    };
    let error = ReleasePolicy::accept(
        &policy_file,
        &conflicting.encode().unwrap(),
        &signer.sign(&conflicting).unwrap(),
        &payload,
        platform,
        150,
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "release-sequence-conflict");
    assert_eq!(std::fs::read(&policy_file).unwrap(), committed);
    std::fs::write(&policy_file, &committed[..32]).unwrap();
    assert!(
        ReleasePolicy::accept(&policy_file, &encoded, &signature, &payload, platform, 150).is_err()
    );
    std::fs::remove_dir_all(profile).unwrap();
}
