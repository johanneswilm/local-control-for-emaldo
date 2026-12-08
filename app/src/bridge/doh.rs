// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Johannes Wilm

use super::net::Resp;

pub const LOCAL_FRONT_A: [u8; 4] = [192, 168, 50, 185];

pub fn resp(query: &[u8]) -> Resp {
    match answer(query) {
        Some(msg) => Resp::bytes("application/dns-message", msg),
        None => Resp::text(400, "bad dns query"),
    }
}

fn answer(query: &[u8]) -> Option<Vec<u8>> {
    if query.len() < 17 {
        return None;
    }
    let id = [query[0], query[1]];
    let qd = u16::from_be_bytes([query[4], query[5]]) as usize;
    if qd != 1 {
        return None;
    }
    let mut pos = 12usize;
    let mut name: Vec<u8> = Vec::new();
    loop {
        let l = *query.get(pos)? as usize;
        pos += 1;
        if l == 0 {
            name.push(0);
            break;
        }
        if l & 0xC0 != 0 {
            return None;
        }
        let lbl = query.get(pos..pos + l)?;
        name.push(l as u8);
        name.extend_from_slice(lbl);
        pos += l;
        if name.len() > 260 {
            return None;
        }
    }
    if pos + 4 > query.len() {
        return None;
    }
    let qtype = u16::from_be_bytes([query[pos], query[pos + 1]]);

    let mut out = Vec::with_capacity(query.len() + 32);
    out.extend_from_slice(&id);
    out.extend_from_slice(&0x8180u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&name);
    out.extend_from_slice(&query[pos..pos + 4]);
    if qtype == 1 {
        out.extend_from_slice(&0xC00Cu16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&60u32.to_be_bytes());
        out.extend_from_slice(&4u16.to_be_bytes());
        out.extend_from_slice(&LOCAL_FRONT_A);
    }
    Some(out)
}
