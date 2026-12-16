//! Have I Been Pwned's password range API, with k-anonymity: only the first five hex digits of
//! each password's SHA-1 leave the computer, and the service pads its answers so their size does
//! not tell which range was asked for. The comparison of the remaining 35 digits happens here.

use keycove_i18n::t;
use crate::{Error, Result, agent, offline, read};
use zeroize::Zeroizing;

const RANGE: &str = "https://api.pwnedpasswords.com/range/";

/// How often each digest appears in known breaches (0 = not found), in the input's order.
pub fn counts(digests: &[[u8; 20]]) -> Result<Vec<u64>> {
    let agent = agent();
    let hexes: Vec<Zeroizing<String>> = digests.iter().map(hex).collect();
    let mut prefixes: Vec<&str> = hexes.iter().map(|hex| &hex[..5]).collect();
    prefixes.sort_unstable();
    prefixes.dedup();

    let mut found = vec![0u64; digests.len()];
    for prefix in prefixes {
        let response = agent
            .get(format!("{RANGE}{prefix}"))
            .header("Add-Padding", "true")
            .call()
            .map_err(offline)?;
        let body = Zeroizing::new(read(response)?);
        let text = std::str::from_utf8(&body).map_err(|_| Error::Api(200, t("unreadable answer").into()))?;
        for (index, digest) in hexes.iter().enumerate() {
            if &digest[..5] != prefix {
                continue;
            }
            found[index] = lookup(text, &digest[5..]);
        }
    }
    Ok(found)
}

fn lookup(range: &str, suffix: &str) -> u64 {
    range
        .lines()
        .filter_map(|line| line.trim().split_once(':'))
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(suffix))
        .and_then(|(_, count)| count.trim().parse().ok())
        .unwrap_or(0)
}

fn hex(digest: &[u8; 20]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(40));
    for byte in digest {
        out.push_str(&format!("{byte:02X}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ranges_with_padding() {
        let range = "0018A45C4D1DEF81644B54AB7F969B88D65:1\r\n1E4C9B93F3F0682250B6CF8331B7EE68FD8:3861493\r\n\
                     FFFF0000000000000000000000000000000:0\r\n";
        assert_eq!(lookup(range, "1E4C9B93F3F0682250B6CF8331B7EE68FD8"), 3_861_493);
        assert_eq!(lookup(range, "1e4c9b93f3f0682250b6cf8331b7ee68fd8"), 3_861_493);
        assert_eq!(lookup(range, "FFFF0000000000000000000000000000000"), 0);
        assert_eq!(lookup(range, "0000000000000000000000000000000000A"), 0);
    }

    /// Asks the real service about "password" (SHA-1 5BAA6…), sending only `5BAA6`.
    /// Needs the network: `cargo test -p keycove-drive -- --ignored`.
    #[test]
    #[ignore]
    fn finds_a_famous_password() {
        let digest: [u8; 20] = [
            0x5b, 0xaa, 0x61, 0xe4, 0xc9, 0xb9, 0x3f, 0x3f, 0x06, 0x82, 0x25, 0x0b, 0x6c, 0xf8, 0x33, 0x1b, 0x7e,
            0xe6, 0x8f, 0xd8,
        ];
        let counts = counts(&[digest, [0x11; 20]]).unwrap();
        assert!(counts[0] > 1_000_000, "{counts:?}");
        assert_eq!(counts[1], 0);
    }
}
