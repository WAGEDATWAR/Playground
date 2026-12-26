//! What the engine's flag parser (`ob_cli::args`) does not know: sizes and tiles of a town.

pub use ob_cli::args::{parse, Parsed, Spec};

/// Parses `WxH` or `WxH:style`.
pub fn parse_size(text: &str) -> Result<(i32, i32, Option<u8>), String> {
    let (dims, style) = match text.split_once(':') {
        Some((d, s)) => (
            d,
            Some(s.parse::<u8>().map_err(|e| format!("style '{s}': {e}"))?),
        ),
        None => (text, None),
    };
    let (w, h) = dims
        .split_once('x')
        .ok_or_else(|| format!("expected WxH (for example 64x48), got '{text}'"))?;
    let w = w.parse::<i32>().map_err(|e| format!("width '{w}': {e}"))?;
    let h = h.parse::<i32>().map_err(|e| format!("height '{h}': {e}"))?;
    Ok((w, h, style))
}

/// Parses `x,y`.
pub fn parse_tile(text: &str) -> Result<(i32, i32), String> {
    let (x, y) = text
        .split_once(',')
        .ok_or_else(|| format!("expected x,y, got '{text}'"))?;
    Ok((
        x.trim()
            .parse::<i32>()
            .map_err(|e| format!("x '{x}': {e}"))?,
        y.trim()
            .parse::<i32>()
            .map_err(|e| format!("y '{y}': {e}"))?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_tiles() {
        assert_eq!(parse_size("64x48").unwrap(), (64, 48, None));
        assert_eq!(parse_size("64x48:1").unwrap(), (64, 48, Some(1)));
        assert!(
            parse_size("64").is_err() && parse_size("axb").is_err() && parse_size("1x2:z").is_err()
        );
        assert_eq!(parse_tile("3,4").unwrap(), (3, 4));
        assert_eq!(parse_tile("-1, 2").unwrap(), (-1, 2));
        assert!(parse_tile("3").is_err());
    }
}
