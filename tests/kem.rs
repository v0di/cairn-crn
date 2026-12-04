use ml_kem::{
    Decapsulate, KeyExport, KeyInit, TryKeyInit,
    ml_kem_1024::{DecapsulationKey, EncapsulationKey},
};

#[test]
#[expect(
    deprecated,
    reason = "NIST vectors supply and check expanded decapsulation keys"
)]
fn official_mlkem1024_keygen_encapsulation_decapsulation_and_key_checks() {
    use ml_kem::ExpandedKeyEncoding;

    let mut counts = [0; 4];
    for line in include_str!("vectors/mlkem1024.txt").lines() {
        let columns: Vec<_> = line.split('|').collect();
        match columns.as_slice() {
            ["keygen", id, d, z, public, secret] => {
                let seed: ml_kem::Seed = hex::decode(format!("{d}{z}"))
                    .unwrap()
                    .as_slice()
                    .try_into()
                    .unwrap();
                let key = DecapsulationKey::new(&seed);
                assert_eq!(
                    hex::encode(key.encapsulation_key().to_bytes()),
                    *public,
                    "keygen {id}"
                );
                assert_eq!(
                    hex::encode(key.to_expanded_bytes()),
                    *secret,
                    "expanded key {id}"
                );
                counts[0] += 1;
            }
            ["encap", id, public, message, cipher, shared] => {
                let key = EncapsulationKey::new_from_slice(&hex::decode(public).unwrap()).unwrap();
                let message: ml_kem::B32 =
                    hex::decode(message).unwrap().as_slice().try_into().unwrap();
                let (actual_cipher, actual_shared) = key.encapsulate_deterministic(&message);
                assert_eq!(hex::encode(actual_cipher), *cipher, "encapsulation {id}");
                assert_eq!(
                    hex::encode(actual_shared),
                    *shared,
                    "encapsulation shared key {id}"
                );
                counts[1] += 1;
            }
            ["decap", id, secret, cipher, shared] => {
                let secret = hex::decode(secret).unwrap();
                let key =
                    DecapsulationKey::from_expanded_bytes(&secret.as_slice().try_into().unwrap())
                        .unwrap();
                let actual = key
                    .decapsulate_slice(&hex::decode(cipher).unwrap())
                    .unwrap();
                assert_eq!(
                    hex::encode(actual),
                    *shared,
                    "decapsulation shared key {id}"
                );
                counts[2] += 1;
            }
            ["check", id, public, expected] => {
                let checked = EncapsulationKey::new_from_slice(&hex::decode(public).unwrap());
                assert_eq!(
                    checked.is_ok(),
                    expected.parse::<bool>().unwrap(),
                    "public key check {id}"
                );
                counts[3] += 1;
            }
            _ => panic!("unexpected fixture shape"),
        }
    }
    assert_eq!(counts, [25, 25, 10, 10]);
}
