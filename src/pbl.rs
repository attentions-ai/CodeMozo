//! Reads the source that a PowerBuilder library (`.pbl`) keeps beside its compiled objects.
//!
//! A library is made of blocks of 512 bytes. Its nodes (`NOD*`, six blocks each) form a tree whose
//! root is the first node. A node holds entries (`ENT*`): the name of an object, its size, and the
//! first block of a chain of data blocks (`DAT*`). The
//! data is the object's comment and then its source. A library from PowerBuilder 10 or later
//! keeps names and source in UTF-16, an older one in the Windows code page. Only the source is
//! read: an object whose name ends in `.sr?`, as `w_main.srw`.

/// One object of a library: its name, as `w_main.srw`, and its source
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub source: String,
}

const BLOCK: usize = 512;

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

fn text(bytes: &[u8], wide: bool) -> String {
    match wide {
        true => {
            let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
            String::from_utf16_lossy(&units)
        }
        // The Windows code page is Latin-1 for every byte that a name or a keyword uses.
        false => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// The source objects of a library, in the order of its nodes. An object whose chain of blocks
/// is broken is left out.
pub fn sources(data: &[u8]) -> Vec<Entry> {
    if !data.starts_with(b"HDR*") {
        return Vec::new();
    }
    let wide = data.get(4..6) == Some(b"P\0");
    let mut out = Vec::new();
    for node in nodes(data) {
        let count = u16_at(data, node + 20).unwrap_or(0);
        let mut at = node + 32;
        for _ in 0..count {
            let Some(entry) = read_entry(data, at, wide) else { break };
            at = entry.0;
            if let Some(found) = entry.1 {
                out.push(found);
            }
        }
    }
    out
}

/// The nodes of the tree, from the first node down its left and right links. A node that the tree
/// does not reach is space that the library has freed.
fn nodes(data: &[u8]) -> Vec<usize> {
    let is_node = |at: usize| data.get(at..at + 4) == Some(b"NOD*");
    let Some(root) = (0..data.len()).step_by(BLOCK).find(|&at| is_node(at)) else { return Vec::new() };
    let mut found = Vec::new();
    let mut todo = vec![root];
    while let Some(node) = todo.pop() {
        if found.contains(&node) || !is_node(node) {
            continue;
        }
        found.push(node);
        // The left link, then the right one; the one between them points to the parent.
        todo.extend([4, 12].into_iter().filter_map(|link| u32_at(data, node + link)).filter(|&next| next != 0));
    }
    found.sort_unstable();
    found
}

/// The entry at `at`: where the next one starts, and the object when it is source
fn read_entry(data: &[u8], at: usize, wide: bool) -> Option<(usize, Option<Entry>)> {
    if data.get(at..at + 4) != Some(b"ENT*") {
        return None;
    }
    let fields = at + if wide { 12 } else { 8 };
    let first = u32_at(data, fields)?;
    let size = u32_at(data, fields + 4)?;
    let comment = u16_at(data, fields + 12)?;
    let name_len = u16_at(data, fields + 14)?;
    let name_at = fields + 16;
    let name = text(data.get(name_at..name_at + name_len)?, wide).trim_end_matches('\0').to_string();
    let next = name_at + name_len;
    let is_source = name.rsplit_once('.').is_some_and(|(_, ext)| ext.len() == 3 && ext[..2].eq_ignore_ascii_case("sr"));
    if !is_source {
        return Some((next, None));
    }
    let Some(body) = chain(data, first, size) else { return Some((next, None)) };
    let skip = comment * if wide { 2 } else { 1 };
    // Some libraries end the source with a NUL.
    let source = text(body.get(skip..).unwrap_or_default(), wide).trim_end_matches('\0').to_string();
    Some((next, Some(Entry { name, source })))
}

/// The bytes of a chain of data blocks, when it holds all `size` of them
fn chain(data: &[u8], mut block: usize, size: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(size);
    // A chain is never longer than the library.
    for _ in 0..data.len() / BLOCK + 1 {
        if out.len() >= size || block == 0 {
            break;
        }
        if data.get(block..block + 4) != Some(b"DAT*") {
            return None;
        }
        let next = u32_at(data, block + 4)?;
        let len = u16_at(data, block + 8)?;
        out.extend_from_slice(data.get(block + 10..block + 10 + len)?);
        block = next;
    }
    (out.len() >= size).then(|| {
        out.truncate(size);
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(s: &str, wide: bool) -> Vec<u8> {
        match wide {
            true => s.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            false => s.bytes().collect(),
        }
    }

    /// A small library: a header, one node with the given entries, and their data in chains of
    /// blocks that hold `per_block` bytes each
    fn library(objects: &[(&str, &str, &str)], wide: bool, per_block: usize) -> Vec<u8> {
        let mut data = vec![0u8; BLOCK * 8];
        data[..4].copy_from_slice(b"HDR*");
        data[4..4 + encode("PowerBuilder", wide).len()].copy_from_slice(&encode("PowerBuilder", wide));
        let node = BLOCK * 2;
        data[node..node + 4].copy_from_slice(b"NOD*");
        data[node + 20..node + 22].copy_from_slice(&(objects.len() as u16).to_le_bytes());
        let mut at = node + 32;
        for (name, comment, source) in objects {
            let body = [encode(comment, wide), encode(source, wide)].concat();
            let first = data.len();
            for (i, part) in body.chunks(per_block).enumerate() {
                let here = data.len();
                let mut block = vec![0u8; BLOCK];
                block[..4].copy_from_slice(b"DAT*");
                let next = if (i + 1) * per_block < body.len() { here + BLOCK } else { 0 };
                block[4..8].copy_from_slice(&(next as u32).to_le_bytes());
                block[8..10].copy_from_slice(&(part.len() as u16).to_le_bytes());
                block[10..10 + part.len()].copy_from_slice(part);
                data.extend(block);
            }
            let named = encode(&format!("{name}\0"), wide);
            let mut entry = b"ENT*".to_vec();
            entry.extend(encode("0600", wide));
            entry.extend((first as u32).to_le_bytes());
            entry.extend((body.len() as u32).to_le_bytes());
            entry.extend(0u32.to_le_bytes());
            entry.extend((comment.chars().count() as u16).to_le_bytes());
            entry.extend((named.len() as u16).to_le_bytes());
            entry.extend(named);
            data[at..at + entry.len()].copy_from_slice(&entry);
            at += entry.len();
        }
        data
    }

    #[test]
    fn reads_the_source_of_each_object() {
        for wide in [true, false] {
            let long = format!("forward\r\nglobal type w_dock from window\r\nend type\r\n{}", "// a line of code\r\n".repeat(80));
            let data = library(
                &[("w_dock.srw", "The dock", &long), ("w_dock.win", "", "compiled"), ("f_tide.srf", "", "global function integer f_tide ()")],
                wide,
                502,
            );
            let found = sources(&data);
            assert_eq!(found.len(), 2, "wide {wide}");
            assert_eq!(found[0], Entry { name: "w_dock.srw".into(), source: long.clone() });
            assert_eq!(found[1].source, "global function integer f_tide ()");
        }
    }

    #[test]
    fn reads_the_nodes_that_the_tree_reaches() {
        let mut data = library(&[("w_quay.srw", "", "global type w_quay from window")], true, 502);
        // A second node to the right of the first, and a freed one that nothing reaches
        let (second, freed) = (BLOCK * 3, BLOCK * 5);
        let source = data[BLOCK * 2..BLOCK * 3].to_vec();
        data[second..second + BLOCK].copy_from_slice(&source);
        data[freed..freed + BLOCK].copy_from_slice(&source);
        data[BLOCK * 2 + 12..BLOCK * 2 + 16].copy_from_slice(&(second as u32).to_le_bytes());
        assert_eq!(sources(&data).len(), 2);
    }

    #[test]
    fn leaves_out_an_object_whose_chain_is_broken() {
        let mut data = library(&[("n_crane.sru", "", &"x".repeat(900))], true, 502);
        // The second block of the chain is no data block.
        let second = BLOCK * 9;
        data[second..second + 4].copy_from_slice(b"FRE*");
        assert!(sources(&data).is_empty());
        assert!(sources(b"not a library").is_empty());
    }
}
