use lugsnap_domain::Rect;

/// Parses slurp's default output format: `"<x>,<y> <width>x<height>"`.
pub(crate) fn parse_region_geometry(input: &str) -> Result<Rect, String> {
    let mut tokens = input.split_whitespace();
    let origin = tokens.next().ok_or_else(|| "missing origin".to_owned())?;
    let size = tokens.next().ok_or_else(|| "missing size".to_owned())?;
    if tokens.next().is_some() {
        return Err("expected exactly two tokens (`x,y wxh`)".to_owned());
    }

    let (x, y) = origin
        .split_once(',')
        .ok_or_else(|| "origin must be formatted as `x,y`".to_owned())?;
    let (width, height) = size
        .split_once('x')
        .ok_or_else(|| "size must be formatted as `widthxheight`".to_owned())?;

    let x = x
        .parse::<i32>()
        .map_err(|_| format!("invalid x coordinate `{x}`"))?;
    let y = y
        .parse::<i32>()
        .map_err(|_| format!("invalid y coordinate `{y}`"))?;
    let width = width
        .parse::<u32>()
        .map_err(|_| format!("invalid width `{width}`"))?;
    let height = height
        .parse::<u32>()
        .map_err(|_| format!("invalid height `{height}`"))?;

    Rect::new(x, y, width, height).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_slurp_format() {
        let rect = parse_region_geometry("10,20 300x400\n").expect("valid geometry");
        assert_eq!(rect, Rect::new(10, 20, 300, 400).expect("valid rect"));
    }

    #[test]
    fn parses_negative_origins() {
        let rect = parse_region_geometry("-1920,-1080 500x250").expect("valid geometry");
        assert_eq!(rect, Rect::new(-1920, -1080, 500, 250).expect("valid rect"));
    }

    #[test]
    fn rejects_malformed_geometry() {
        for input in [
            "",
            "10,20",
            "10,20 300x400 extra",
            "10;20 300x400",
            "10,20 300*400",
            "a,20 300x400",
            "10,20 300x0",
            "10,20 0x400",
            "-10,20 -300x400",
        ] {
            assert!(parse_region_geometry(input).is_err(), "accepted `{input}`");
        }
    }
}
