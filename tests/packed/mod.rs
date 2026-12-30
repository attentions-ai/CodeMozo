//! What a page of `codemozo view` holds, for the tests that look for a name or a password in it

/// The page with its data unpacked. As it is written, no name can be seen in it.
pub fn whole(page: &str) -> String {
    let start = page.find("id=\"data\">").unwrap() + 10;
    let end = start + page[start..].find("</script>").unwrap();
    let letters = |b: u8| match b {
        b'A'..=b'Z' => b - b'A',
        b'a'..=b'z' => b - b'a' + 26,
        b'0'..=b'9' => b - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let mut bytes = Vec::new();
    for four in page.as_bytes()[start..end].chunks(4) {
        let known = four.iter().filter(|b| **b != b'=').count();
        let all = four.iter().fold(0u32, |all, b| all << 6 | if *b == b'=' { 0 } else { u32::from(letters(*b)) });
        bytes.extend(&all.to_be_bytes()[1..known]);
    }
    let data = String::from_utf8(miniz_oxide::inflate::decompress_to_vec_zlib(&bytes).unwrap()).unwrap();
    format!("{}{data}{}", &page[..start], &page[end..])
}
