//! The kernel's own commands: test vectors, random draws, hashes and entity ids.

use crate::Command;
use ob_kernel::game::Game;
use ob_kernel::hash::hash_canon;
use ob_kernel::id::{EntityId, KindSet};
use ob_kernel::rng::{Key, Rng, Seed, Stream};
use ob_kernel::vectors;
use std::process::ExitCode;

/// `selftest`, `rand`, `hash` and `id`, with the random streams and entity kinds of the game.
pub fn commands<G: Game>() -> Vec<Command> {
    vec![
        Command::new(
            "selftest",
            "\
    {tool} selftest
        Run the determinism test vectors (published and pinned). Exit 1 on any failure.
",
            |_| Ok(selftest()),
        ),
        Command::new(
            "rand",
            "\
    {tool} rand <seed-text> <stream> [--key <k>]... [--count <n>] [--range <n>] [--chance <permille>]
        Print draws for (seed, stream, keys). Keys: an integer, an entity id, or text;
        prefix with int: / id: / str: to force a type.
",
            |args| rand_cmd::<G>(args),
        ),
        Command::new(
            "hash",
            "\
    {tool} hash <file.json> [--show]
        Parse JSON (integers only), print its canonical form (--show) and its BLAKE3 state hash.
",
            hash_cmd,
        ),
        Command::new(
            "id",
            "\
    {tool} id <text>              Parse an entity id and show its parts.
    {tool} id <kind> <counter>    Format an id from a kind and a decimal counter.
",
            |args| id_cmd::<G>(args),
        ),
    ]
}

fn selftest() -> ExitCode {
    let results = vectors::run();
    let mut failed = 0;
    for r in &results {
        let tag = match r.origin {
            vectors::Origin::Published => "published",
            vectors::Origin::Pinned => "pinned   ",
        };
        if r.passed() {
            println!("PASS  {tag}  {}", r.name);
        } else {
            failed += 1;
            println!(
                "FAIL  {tag}  {}\n        expected {}\n        actual   {}",
                r.name, r.expected, r.actual
            );
        }
    }
    println!("\n{} vectors, {} failed", results.len(), failed);
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// An owned key parsed from the command line.
#[derive(Debug, PartialEq, Eq)]
enum OwnedKey {
    Int(i64),
    Str(String),
    Id(EntityId),
}

fn parse_key(kinds: &KindSet, text: &str) -> Result<OwnedKey, String> {
    if let Some(rest) = text.strip_prefix("int:") {
        return rest
            .parse()
            .map(OwnedKey::Int)
            .map_err(|e| format!("bad int key '{rest}': {e}"));
    }
    if let Some(rest) = text.strip_prefix("id:") {
        return EntityId::parse(kinds, rest)
            .map(OwnedKey::Id)
            .map_err(|e| format!("bad id key '{rest}': {e}"));
    }
    if let Some(rest) = text.strip_prefix("str:") {
        return Ok(OwnedKey::Str(rest.to_owned()));
    }
    if let Ok(n) = text.parse::<i64>() {
        return Ok(OwnedKey::Int(n));
    }
    if let Ok(id) = EntityId::parse(kinds, text) {
        return Ok(OwnedKey::Id(id));
    }
    Ok(OwnedKey::Str(text.to_owned()))
}

fn flag_value<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    *i += 1;
    args.get(*i)
        .map(String::as_str)
        .ok_or_else(|| format!("{flag} needs a value"))
}

fn rand_cmd<G: Game>(args: &[String]) -> Result<ExitCode, String> {
    let (seed_text, stream) = match (args.first(), args.get(1)) {
        (Some(a), Some(b)) => (a.as_str(), b.as_str()),
        _ => return Err("rand needs <seed-text> <stream>".to_owned()),
    };
    let mut keys = Vec::new();
    let (mut count, mut range, mut chance) = (8u32, None::<u32>, None::<i32>);
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--key" => keys.push(parse_key(G::kinds(), flag_value(args, &mut i, "--key")?)?),
            "--count" => {
                count = flag_value(args, &mut i, "--count")?
                    .parse()
                    .map_err(|e| format!("--count: {e}"))?
            }
            "--range" => {
                range = Some(
                    flag_value(args, &mut i, "--range")?
                        .parse()
                        .map_err(|e| format!("--range: {e}"))?,
                )
            }
            "--chance" => {
                chance = Some(
                    flag_value(args, &mut i, "--chance")?
                        .parse()
                        .map_err(|e| format!("--chance: {e}"))?,
                )
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }
    let borrowed: Vec<Key<'_>> = keys
        .iter()
        .map(|k| match k {
            OwnedKey::Int(n) => Key::Int(*n),
            OwnedKey::Str(s) => Key::Str(s),
            OwnedKey::Id(id) => Key::Id(*id),
        })
        .collect();
    let seed = Seed::from_text(seed_text);
    let rng = Rng::new(seed, Stream::parse(G::streams(), stream), &borrowed);
    println!(
        "seed {seed_text:?} -> {:016x}   stream {stream:?}   keys {keys:?}",
        seed.0
    );
    let chance = chance
        .map(|p| ob_kernel::num::Permille::new(p).map_err(|e| format!("--chance: {e}")))
        .transpose()?;
    for c in 0..count {
        let mut line = format!("[{c:>4}]  draw {:08x}", rng.draw(c));
        if let Some(n) = range {
            match rng.range(c, n) {
                Some(v) => line.push_str(&format!("   range({n}) = {v}")),
                None => line.push_str("   range: n must be > 0"),
            }
        }
        if let Some(p) = chance {
            line.push_str(&format!("   chance({p}) = {}", rng.chance(c, p)));
        }
        println!("{line}");
    }
    Ok(ExitCode::SUCCESS)
}

fn hash_cmd(args: &[String]) -> Result<ExitCode, String> {
    let path = args.first().ok_or("hash needs <file.json>")?;
    let show = args.iter().skip(1).any(|a| a == "--show");
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let canon = ob_kernel::canon::json::parse(&text).map_err(|e| format!("{path}: {e}"))?;
    if show {
        println!("{}", canon.to_canonical_string());
    }
    println!("{}", hash_canon(&canon));
    Ok(ExitCode::SUCCESS)
}

fn id_cmd<G: Game>(args: &[String]) -> Result<ExitCode, String> {
    match args {
        [text] => {
            let id = EntityId::parse(G::kinds(), text).map_err(|e| format!("{e}"))?;
            println!(
                "{id}  kind={} (code {})  counter={} (decimal)",
                id.kind().prefix(),
                id.kind().number(),
                id.counter()
            );
            Ok(ExitCode::SUCCESS)
        }
        [kind, counter] => {
            let kind = G::kinds()
                .from_prefix(kind)
                .ok_or_else(|| format!("unknown kind '{kind}'"))?;
            let n: u32 = counter.parse().map_err(|e| format!("counter: {e}"))?;
            println!("{}", EntityId::new(kind, n));
            Ok(ExitCode::SUCCESS)
        }
        _ => Err("id needs <text> or <kind> <counter>".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_sample::{Orchard, TREE};

    fn kinds() -> KindSet {
        KindSet::new(Orchard::kinds().iter()).unwrap()
    }

    #[test]
    fn keys_parse_with_inference_and_overrides() {
        assert_eq!(parse_key(&kinds(), "42"), Ok(OwnedKey::Int(42)));
        assert_eq!(parse_key(&kinds(), "-7"), Ok(OwnedKey::Int(-7)));
        assert_eq!(
            parse_key(&kinds(), "tree_1a"),
            Ok(OwnedKey::Id(EntityId::new(TREE, 46)))
        );
        assert_eq!(
            parse_key(&kinds(), "hello"),
            Ok(OwnedKey::Str("hello".into()))
        );
        assert_eq!(
            parse_key(&kinds(), "str:42"),
            Ok(OwnedKey::Str("42".into()))
        );
        assert_eq!(parse_key(&kinds(), "int:9"), Ok(OwnedKey::Int(9)));
        assert!(parse_key(&kinds(), "int:x").is_err());
        assert!(parse_key(&kinds(), "id:nope").is_err());
    }

    #[test]
    fn the_strict_parser_accepts_integers_and_rejects_floats_and_duplicate_keys() {
        use ob_kernel::canon::json::parse;
        assert_eq!(
            parse(r#"{"b":[1,-2,true,null],"a":"x"}"#)
                .unwrap()
                .to_canonical_string(),
            r#"{"a":"x","b":[1,-2,true,null]}"#
        );
        assert_eq!(
            parse("18446744073709551615").unwrap().to_canonical_string(),
            "18446744073709551615"
        );
        for bad in ["1.5", "1e3", r#"{"x":[0.1]}"#, r#"{"a":1,"a":2}"#] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn json_key_order_does_not_change_the_hash() {
        use ob_kernel::canon::json::parse;
        let a = parse(r#"{"x":1,"y":2}"#).unwrap();
        let b = parse(r#"{ "y": 2, "x": 1 }"#).unwrap();
        assert_eq!(hash_canon(&a), hash_canon(&b));
    }
}
