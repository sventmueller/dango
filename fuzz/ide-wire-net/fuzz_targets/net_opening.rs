#![no_main]

use ide_wire_net::opening::{Answer, Opening, Pairing, proof, proof_holds};
use ide_wire_net::{Key, read_frame, unhex, write_frame};
use libfuzzer_sys::fuzz_target;

const KEY: Key = Key([3; 32]);
const BINDING: [u8; 32] = [7; 32];

// What a device that nobody knows yet may send: frames are read to their end and no further, and an opening reads back
// as itself, proves nothing without the key and pairs nothing without the code.
fuzz_target!(|data: &[u8]| {
    let mut rest = data;
    while let Ok(Some(body)) = read_frame(&mut rest) {
        let mut framed = Vec::new();
        write_frame(&mut framed, &body).expect("into memory");
        framed.extend_from_slice(b"after");
        let mut reader = framed.as_slice();
        assert_eq!(
            read_frame(&mut reader).expect("a frame this build wrote"),
            Some(body.clone())
        );
        assert_eq!(reader, b"after");
        opening(&body);
        answer(&body);
    }
    opening(data);
    answer(data);
});

fn opening(body: &[u8]) {
    let Some(opening) = Opening::from_body(body) else {
        return;
    };
    assert_eq!(Opening::from_body(&opening.to_body()).as_ref(), Some(&opening));
    match opening {
        Opening::Prove { proof: given, .. } => {
            let right = unhex(&given) == unhex(&proof(&KEY, &BINDING));
            assert_eq!(proof_holds(&KEY, &BINDING, &given), right);
        }
        Opening::Pair { message, .. } => {
            let (server, _) = Pairing::server("123456", &BINDING).expect("randomness");
            if let Some(shared) = server.finish(&message) {
                assert!(!shared.is_confirmed_by(&message));
            }
        }
        Opening::Confirm { .. } | Opening::Connect { .. } => {}
    }
}

fn answer(body: &[u8]) {
    if let Some(answer) = Answer::from_body(body) {
        assert_eq!(Answer::from_body(&answer.to_body()).as_ref(), Some(&answer));
    }
}
