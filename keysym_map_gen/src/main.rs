// - Rewrote to create a name-to-keysym lookup
/* Copyright 2022-2023 John Nunley
 * Copyright © 2024 wysiwys
 *
 * Permission is hereby granted, free of charge, to any person obtaining a
 * copy of this software and associated documentation files (the "Software"),
 * to deal in the Software without restriction, including without limitation
 * the rights to use, copy, modify, merge, publish, distribute, sublicense,
 * and/or sell copies of the Software, and to permit persons to whom the
 * Software is furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice (including the next
 * paragraph) shall be included in all copies or substantial portions of the
 * Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL
 * THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
 * FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
 * DEALINGS IN THE SOFTWARE.
 *
 */

//! A generator that takes the keysyms defined in libxkbcommon's
//! `xkbcommon-keysyms.h` and compiles them into the keysym lookup
//! tables and the keysym bounds derived from them.
//!
//! libxkbcommon derives its own tables and bounds from the same header
//! (see its `scripts/update-keysyms-derived-headers.py`), so the names,
//! their order and the bounds match the libxkbcommon release that
//! provides the header.

use anyhow::Result;
use regex::Regex;
use std::{
    collections::BTreeMap,
    env,
    fmt::Write as _,
    fs,
    io::{prelude::*, BufReader, BufWriter},
};

fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    let mut args = env::args_os().skip(1);
    let inpath = args.next().expect("path to xkbcommon-keysyms.h");
    let outpath = args.next().expect("output file name");

    tracing::info!("Opening {:?}", inpath);
    let infile = BufReader::new(fs::File::open(&inpath)?);
    let mut outfile = BufWriter::new(fs::File::create(outpath)?);

    write!(
        outfile,
        r#"
// This file was automatically generated using keysym_map_gen.
/* Copyright 2022-2023 John Nunley
 * Copyright © 2024 wysiwys
 *
 * Permission is hereby granted, free of charge, to any person obtaining a
 * copy of this software and associated documentation files (the "Software"),
 * to deal in the Software without restriction, including without limitation
 * the rights to use, copy, modify, merge, publish, distribute, sublicense,
 * and/or sell copies of the Software, and to permit persons to whom the
 * Software is furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice (including the next
 * paragraph) shall be included in all copies or substantial portions of the
 * Software.
 *
 * THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL
 * THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
 * FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
 * DEALINGS IN THE SOFTWARE.
 *
 */
use xkeysym::Keysym;
"#
    )?;

    // we're looking for lines of the following form:
    // #define XKB_KEY_{some key name} {some hexadecimal key code}
    let line_matcher = Regex::new(r#"^#define\s+XKB_KEY_(\w+)\s+0x([0-9a-fA-F]+)\b"#)?;

    let mut data = Vec::new();
    for line in infile.lines() {
        let line = line?;
        if let Some(captures) = line_matcher.captures(&line) {
            let value = u32::from_str_radix(&captures[2], 16)?;
            data.push((value, captures[1].to_string()));
        }
    }

    // the canonical name of a keysym is the first name defined for it
    let mut canonical_names = BTreeMap::new();
    for (value, name) in &data {
        canonical_names.entry(*value).or_insert(name.as_str());
    }

    const MIN_UNICODE_KEYSYM: u32 = 0x01000100;
    const MAX_UNICODE_KEYSYM: u32 = 0x0110ffff;
    const MAX_UNICODE_NAME: &str = "U10FFFF";
    const MAX_KEYSYM_NAME: &str = "0x1fffffff";

    let keysym_min = *canonical_names.keys().next().expect("no keysyms found");
    let keysym_max = *canonical_names.keys().next_back().unwrap();
    let longest_canonical_name = canonical_names
        .values()
        .chain(&[MAX_UNICODE_NAME, MAX_KEYSYM_NAME])
        .map(|name| name.len())
        .max()
        .unwrap();

    writeln!(
        outfile,
        "
pub const XKB_KEYSYM_MIN_ASSIGNED: u32 = {:#x};
pub const XKB_KEYSYM_MAX_ASSIGNED: u32 = {:#x};
pub const XKB_KEYSYM_MIN_EXPLICIT: u32 = {:#x};
pub const XKB_KEYSYM_MAX_EXPLICIT: u32 = {:#x};
pub const XKB_KEYSYM_COUNT_EXPLICIT: usize = {};
pub const XKB_KEYSYM_NAME_MAX_SIZE: usize = {};",
        keysym_min.min(MIN_UNICODE_KEYSYM),
        keysym_max.max(MAX_UNICODE_KEYSYM),
        keysym_min,
        keysym_max,
        canonical_names.len(),
        // Extra byte for terminating NULL, as in libxkbcommon
        longest_canonical_name + 1,
    )?;

    let mut name_to_keysym_icase = data.clone();
    name_to_keysym_icase.sort_by(|a, b| {
        let a_lower = a.1.to_lowercase();
        let b_lower = b.1.to_lowercase();

        match (a_lower, b_lower) {
            (p, q) if p < q => std::cmp::Ordering::Less,
            (p, q) if p > q => std::cmp::Ordering::Greater,
            _ => a.1.partial_cmp(&b.1).unwrap(),
        }
    });

    // sort data by keysym value; the sort is stable, so names of the
    // same keysym keep the header order and the canonical name is first
    data.sort_by_key(|&(value, _)| value);

    // The phf_map
    let mut keysym_dump = format!(
        "
use phf::phf_ordered_map;
#[allow(unreachable_patterns)]
pub(crate) static KEYSYM_TO_NAME: [(Keysym, &str); {}] = [\n",
        data.len()
    );
    data.iter().for_each(|(value, name)| {
        // Write a match entry for it.
        writeln!(
            keysym_dump,
            "        (Keysym::new({:#x}), \"{}\"),",
            value, name
        )
        .unwrap();
    });
    // Write out the keysym dump.
    keysym_dump.push_str(
        "
];",
    );

    let mut name_to_keysym = "
#[allow(unreachable_patterns)]
pub(crate) static NAME_TO_KEYSYM: phf::OrderedMap<&'static str, Keysym> = phf_ordered_map! {\n"
        .to_string();

    name_to_keysym_icase.iter().for_each(|(value, name)| {
        // Write a match entry for it.
        writeln!(
            name_to_keysym,
            "        \"{}\" => Keysym::new({:#x}),",
            name, value
        )
        .unwrap();
    });
    // Write out the keysym dump.
    name_to_keysym.push_str(
        "
};",
    );

    writeln!(outfile, "{name_to_keysym}\n{keysym_dump}",)?;

    Ok(())
}
