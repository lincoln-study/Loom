use super::{
    frame::Writer,
    input::{integer, list, number, text, truth},
};
use loom_motion::MediaSource;
use loom_runtime::session::Input;
use std::collections::{HashMap, HashSet};

const DECIMAL_BASES: [u32; 77] = [
    0x0030, 0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6,
    0x0D66, 0x0DE6, 0x0E50, 0x0ED0, 0x0F20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80,
    0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0,
    0xFF10, 0x104A0, 0x10D30, 0x10D40, 0x11066, 0x110F0, 0x11136, 0x111D0, 0x112F0, 0x11450, 0x114D0,
    0x11650, 0x116C0, 0x116D0, 0x116DA, 0x11730, 0x118E0, 0x11950, 0x11BF0, 0x11C50, 0x11D50, 0x11DA0,
    0x11DE0, 0x11F50, 0x16130, 0x16A60, 0x16AC0, 0x16B50, 0x16D70, 0x1CCF0, 0x1D7CE, 0x1D7D8, 0x1D7E2,
    0x1D7EC, 0x1D7F6, 0x1E140, 0x1E2F0, 0x1E4F0, 0x1E5F1, 0x1E950, 0x1FBF0,
];

fn decimal_digit(ch: char) -> Option<u8> {
    let code = u32::from(ch);
    let idx = DECIMAL_BASES.partition_point(|&base| base <= code);
    let base = *DECIMAL_BASES.get(idx.checked_sub(1)?)?;
    let offset = code - base;
    (offset < 10).then_some(offset as u8)
}

fn decimal_digits(value: &str) -> Vec<u8> {
    loom_strings::characters(value)
        .filter_map(|cluster| {
            let mut chars = cluster.chars();
            let ch = chars.next()?;
            chars.next().is_none().then(|| decimal_digit(ch)).flatten()
        })
        .collect()
}

fn clamp_side(value: f64, least: f64, most: f64) -> f64 {
    value.min(most).max(least)
}

fn settled_window_frame(
    min_w: f64,
    min_h: f64,
    max_w: f64,
    max_h: f64,
    ratio_w: f64,
    ratio_h: f64,
    frame: [f64; 4],
    start: Option<[f64; 4]>,
) -> [f64; 4] {
    let (fx, fy, fw, fh) = (frame[0], frame[1], frame[2], frame[3]);
    let (sw, sh) = if ratio_w > 0.0 && ratio_h > 0.0 {
        let ratio = ratio_w / ratio_h;
        let within = |v: f64, least: f64, most: f64| v > least - 0.5 && v < most + 0.5;
        let rounded = (fw / ratio - fh).abs().min((fh * ratio - fw).abs()) <= 1.0;
        if rounded && within(fw, min_w, max_w) && within(fh, min_h, max_h) {
            (fw, fh)
        } else {
            let follows_width = match start {
                Some([_, _, s_w, s_h]) => (fw - s_w).abs() >= (fh - s_h).abs() * ratio,
                None => fw <= fh * ratio,
            };
            let width = clamp_side(
                if follows_width { fw } else { fh * ratio },
                min_w.max(min_h * ratio),
                max_w.min(max_h * ratio),
            );
            (width.round(), (width / ratio).round())
        }
    } else {
        (clamp_side(fw, min_w, max_w), clamp_side(fh, min_h, max_h))
    };
    let [sx, sy, stw, sth] = start.unwrap_or(frame);
    let leads = |first: f64, last: f64| first.abs() - last.abs() > 0.1;
    let holds_right = leads(fx - sx, (fx + fw) - (sx + stw));
    let holds_bottom = leads(fy - sy, (fy + fh) - (sy + sth));
    [
        if holds_right { fx + fw - sw } else { fx },
        if holds_bottom { fy + fh - sh } else { fy },
        sw,
        sh,
    ]
}

fn standardize_share(path: &str) -> Option<String> {
    if !path.starts_with("//") {
        return None;
    }
    let mut parts = Vec::new();
    for part in path.split('/').filter(|part| !part.is_empty() && *part != ".") {
        if part != ".." {
            parts.push(part);
        } else if parts.len() > 2 {
            parts.pop();
        }
    }
    Some(format!("//{}", parts.join("/")))
}

fn resolve_share(path: &str, target: &str, network: &str) -> String {
    let prefix = format!("{network}/");
    if target.starts_with(&prefix) && !path.starts_with(&prefix) {
        return format!("/{}", &target[network.len()..]);
    }
    if target.starts_with('/') {
        path.to_owned()
    } else {
        target.to_owned()
    }
}

fn spoken_headings<'a>(
    labels: &[&'a str],
    candidates: &[(usize, i64, &'a str)],
) -> Vec<(i64, String)> {
    let mut uses: HashMap<&'a str, usize> = HashMap::new();
    for &label in labels {
        if !label.is_empty() {
            *uses.entry(label).or_insert(0) += 1;
        }
    }
    let mut out = Vec::new();
    for &(index, control, title) in candidates {
        let Some(&label) = labels.get(index) else { continue };
        if uses.get(label).copied().unwrap_or(0) > 1 && !title.is_empty() {
            let heading = if title == title.to_uppercase() {
                loom_strings::capitalized(title).into_owned()
            } else {
                title.to_owned()
            };
            out.push((control, heading));
        }
    }
    out
}

fn node_covers(node: &[Input<'_>]) -> Option<Option<bool>> {
    let [
        Input::Bool(hidden),
        opacity,
        corner_radius,
        Input::Bool(has_corners),
        Input::Bool(has_mask),
        rotation,
        scale,
        bg_alpha,
        material,
        ..,
    ] = *node
    else {
        return None;
    };
    if hidden
        || number(opacity)? < 1.0
        || number(corner_radius)? > 0.0
        || has_corners
        || has_mask
        || number(rotation)? != 0.0
        || number(scale)? != 1.0
    {
        return Some(None);
    }
    if number(bg_alpha)? >= 1.0 {
        return Some(Some(true));
    }
    if matches!(material, Input::Text("ultraDark")) {
        return Some(Some(true));
    }
    Some(Some(false))
}

fn rect_contains(outer: [f64; 4], inner: [f64; 4]) -> bool {
    if outer[2] < 0.0 || outer[3] < 0.0 || inner[2] < 0.0 || inner[3] < 0.0 {
        return false;
    }
    inner[0] >= outer[0]
        && inner[1] >= outer[1]
        && inner[0] + inner[2] <= outer[0] + outer[2]
        && inner[1] + inner[3] <= outer[1] + outer[3]
}

fn rect_intersection(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    (x1 >= x0 && y1 >= y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

fn rect_is_empty(r: [f64; 4]) -> bool {
    r[2] <= 0.0 || r[3] <= 0.0
}

/// A side without a length counts as the point where it starts, as in `CGRect.intersects`.
fn rect_intersects(a: [f64; 4], b: [f64; 4]) -> bool {
    let starts_before_the_end =
        |a: [f64; 4], b: [f64; 4], axis: usize| a[axis] < b[axis] + b[axis + 2] || b[axis + 2] == 0.0 && a[axis] == b[axis];
    (0..2).all(|axis| starts_before_the_end(a, b, axis) && starts_before_the_end(b, a, axis))
}

fn whole_coord(v: f64) -> i64 {
    if v.is_finite() { v.clamp(-1_000_000.0, 1_000_000.0) as i64 } else { 0 }
}

const PLAIN_CAPTURE_KEYS: &[&str] = &[
    "bounds", "position", "anchorPoint", "zPosition", "transform", "sublayerTransform",
    "contentsGravity", "contentsRect", "contentsCenter", "contentsScale", "magnificationFilter",
    "minificationFilter", "backgroundColor", "borderColor", "borderWidth", "cornerRadius",
    "maskedCorners", "masksToBounds", "opacity", "hidden", "doubleSided", "geometryFlipped",
    "shadowColor", "shadowOpacity", "shadowOffset", "shadowRadius", "shadowPath",
    "allowsGroupOpacity", "shouldRasterize", "rasterizationScale",
];

const SHAPE_CAPTURE_KEYS: &[&str] = &[
    "path", "fillColor", "fillRule", "strokeColor", "lineWidth", "lineCap", "lineJoin",
    "miterLimit", "strokeStart", "strokeEnd", "lineDashPattern", "lineDashPhase",
];

const GRADIENT_CAPTURE_KEYS: &[&str] = &["colors", "locations", "startPoint", "endPoint", "type"];

fn capture_keys(kind: u8, include_corner_curve: bool) -> Option<Vec<&'static str>> {
    let mut keys = match kind {
        0 => PLAIN_CAPTURE_KEYS.to_vec(),
        1 => PLAIN_CAPTURE_KEYS.to_vec(),
        2 => PLAIN_CAPTURE_KEYS.to_vec(),
        3 => return Some(SHAPE_CAPTURE_KEYS.to_vec()),
        4 => return Some(GRADIENT_CAPTURE_KEYS.to_vec()),
        _ => return None,
    };
    if include_corner_curve {
        keys.push("cornerCurve");
    }
    match kind {
        1 => keys.extend_from_slice(SHAPE_CAPTURE_KEYS),
        2 => keys.extend_from_slice(GRADIENT_CAPTURE_KEYS),
        _ => {}
    }
    Some(keys)
}

fn exact_pixel_side(side: f64, scale: f64) -> i64 {
    let v = (side * scale).ceil();
    if v.is_finite() && v >= (i64::MIN as f64) && v < -(i64::MIN as f64) {
        v as i64
    } else {
        0
    }
}

fn capture_excludes(
    is_hidden: bool,
    is_skipped: bool,
    is_ancestor: bool,
    bounds: [f64; 4],
    masks_to_bounds: bool,
    has_sublayers: bool,
    local_clip: Option<[f64; 4]>,
) -> bool {
    if is_hidden || is_skipped {
        return true;
    }
    let Some(clip) = local_clip else { return false };
    if is_ancestor {
        return false;
    }
    let expanded = [bounds[0] - 64.0, bounds[1] - 64.0, bounds[2] + 128.0, bounds[3] + 128.0];
    let outside = !rect_intersects(expanded, clip);
    outside && (masks_to_bounds || !has_sublayers)
}

const THEME_FONT_STYLES: &[(&str, f64, &str)] = &[
    ("largeTitle", 26.0, "bold"),
    ("title", 20.0, "semibold"),
    ("title2", 17.0, "semibold"),
    ("headline", 15.0, "semibold"),
    ("body", 13.0, "regular"),
    ("callout", 12.0, "regular"),
    ("subheadline", 12.0, "regular"),
    ("caption", 11.0, "regular"),
    ("footnote", 10.0, "regular"),
];

fn theme_font_style<'a>(
    spec_style: Option<&str>,
    spec_size: Option<f64>,
    spec_weight: Option<&'a str>,
    styles: &[(&str, f64, &'a str)],
) -> (f64, &'a str) {
    let wanted = spec_style.unwrap_or("body");
    let base = styles
        .iter()
        .find(|&&(k, _, _)| k == wanted)
        .or_else(|| styles.iter().find(|&&(k, _, _)| k == "body"))
        .map(|&(_, s, w)| (s, w))
        .unwrap_or((13.0, "regular"));
    let size = spec_size.unwrap_or(base.0).min(200.0).max(1.0);
    (size, spec_weight.unwrap_or(base.1))
}

fn theme_font_source(digits: bool, monospaced: bool, design_name: Option<&str>) -> u8 {
    if digits {
        0
    } else if monospaced {
        1
    } else if design_name == Some("app") {
        2
    } else {
        3
    }
}

fn theme_font_native<'a>(
    style: Option<&str>,
    digits: bool,
    monospaced: bool,
    design_name: Option<&str>,
    feature_set: i64,
    weight: Option<&str>,
    size: Option<f64>,
    fonts: &[(&'a str, f64)],
) -> Option<&'a str> {
    let style = style?;
    if digits || monospaced || design_name.is_some() || feature_set != 0 {
        return None;
    }
    if let Some(weight) = weight {
        let variant_key = format!("{style}.{weight}");
        if let Some(&(k, s)) = fonts.iter().find(|&&(k, _)| k == variant_key)
            && size.is_none_or(|wanted| wanted == s)
        {
            return Some(k);
        }
    }
    let &(k, s) = fonts.iter().find(|&&(k, _)| k == style)?;
    size.is_none_or(|wanted| wanted == s).then_some(k)
}

fn theme_font_face_name(family: &str, styles: &[(bool, &str)], italic: bool) -> String {
    let face = styles.iter().rev().find(|&&(ok, _)| ok).map_or("Regular", |&(_, name)| name);
    let suffix = if italic {
        if face == "Regular" { "Italic".to_owned() } else { format!("{face}Italic") }
    } else {
        face.to_owned()
    };
    if suffix.is_empty() { family.to_owned() } else { format!("{family}-{suffix}") }
}

fn optional_text<'a>(value: Input<'a>) -> Option<Option<&'a str>> {
    match value {
        Input::Null => Some(None),
        Input::Text(s) => Some(Some(s)),
        _ => None,
    }
}

fn optional_number(value: Input<'_>) -> Option<Option<f64>> {
    match value {
        Input::Null => Some(None),
        other => Some(Some(number(other)?)),
    }
}

fn element_reach(
    bounds: [f64; 4],
    whole: [f64; 4],
    own_hidden: bool,
    disabled: bool,
    responds: bool,
    outside_advice: &str,
    clipped_advice: &str,
    ancestors: &[(&str, bool, bool, bool, [f64; 4])],
) -> (Option<[f64; 4]>, u8, String, Option<String>, Option<String>) {
    let mut visible = if own_hidden { None } else { rect_intersection(whole, bounds) };
    if visible.is_some() {
        for &(_, hidden, clips, _, frame) in ancestors {
            if hidden {
                visible = None;
                break;
            }
            if clips {
                visible = visible.and_then(|v| rect_intersection(v, frame));
            }
        }
    }
    let is_visible = visible.is_some_and(|r| !rect_is_empty(r));
    let (obstacle_kind, obstacle_detail) = if is_visible {
        (0u8, String::new())
    } else if own_hidden {
        (1, String::new())
    } else if let Some(&(id, _, _, _, _)) = ancestors.iter().find(|&&(_, hidden, _, _, _)| hidden) {
        (1, if id.is_empty() { "a view".to_owned() } else { format!("#{id}") })
    } else if rect_is_empty(whole) {
        (2, String::new())
    } else if rect_intersection(whole, bounds).is_none_or(rect_is_empty) {
        (3, String::new())
    } else if let Some(&(id, _, _, is_scroll, _)) = ancestors
        .iter()
        .find(|&&(_, _, clips, _, frame)| clips && rect_intersection(whole, frame).is_none_or(rect_is_empty))
    {
        let fallback = if is_scroll { "its scroll view" } else { "a clipping view around it" };
        (4, if id.is_empty() { fallback.to_owned() } else { format!("#{id}") })
    } else {
        (5, String::new())
    };
    let place = format!(
        "x {}, y {}, {}×{}",
        whole_coord(whole[0]),
        whole_coord(whole[1]),
        whole_coord(whole[2]),
        whole_coord(whole[3]),
    );
    let hidden_reason = match obstacle_kind {
        0 => None,
        1 => Some(if obstacle_detail.is_empty() {
            "it is hidden or fully transparent".to_owned()
        } else {
            format!("{obstacle_detail} around it is hidden or fully transparent")
        }),
        2 => Some(format!("it has no size ({place})")),
        3 => Some(format!(
            "it is outside the {}×{} viewport ({place}); {outside_advice}",
            whole_coord(bounds[2]),
            whole_coord(bounds[3]),
        )),
        4 => Some(format!("it is clipped by {obstacle_detail} ({place}); {clipped_advice}")),
        _ => Some(format!("it is not visible ({place})")),
    };
    let tap_problem = if let Some(ref reason) = hidden_reason {
        Some(reason.clone())
    } else if !disabled && !responds {
        Some("it does not respond to taps; give it .onTap { … }, or tap the Button, Toggle or other control itself".to_owned())
    } else {
        None
    };
    (visible, obstacle_kind, obstacle_detail, hidden_reason, tap_problem)
}

fn record_field<'a>(fields: &[(&'a str, Input<'a>)], key: &str) -> Option<Input<'a>> {
    fields.iter().find(|&&(name, _)| name == key).map(|&(_, v)| v)
}

fn value_as_int(value: Input<'_>) -> Option<i64> {
    match value {
        Input::Int(i) => Some(i),
        Input::Double(d) if d.is_finite() && d.abs() < 9.2e18 => Some(d as i64),
        Input::Bool(b) => Some(i64::from(b)),
        Input::Text(s) => s.parse::<i64>().ok(),
        _ => None,
    }
}

fn value_text(value: Input<'_>) -> String {
    match value {
        Input::Null => String::new(),
        Input::Bool(b) => if b { "true" } else { "false" }.to_owned(),
        Input::Int(i) => i.to_string(),
        Input::Double(d) => format!("{d}"),
        Input::Text(s) => s.to_owned(),
        _ => String::new(),
    }
}

fn parse_bar_buttons<'a>(value: Input<'a>) -> Vec<(String, bool, &'a str, Option<&'a str>, bool, bool, bool)> {
    let Input::List(items) = value else { return Vec::new() };
    let mut specs = Vec::new();
    let mut seen = HashSet::new();
    for (index, &item) in items.iter().enumerate() {
        let Input::Record(fields) = item else { continue };
        let (is_text, content) = if let Some(Input::Text(title)) = record_field(fields, "title") {
            (true, title)
        } else if let Some(Input::Text(image)) = record_field(fields, "image") {
            (false, image)
        } else {
            continue;
        };
        let id = match record_field(fields, "id") {
            Some(Input::Text(s)) => s.to_owned(),
            _ => index.to_string(),
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let label = record_field(fields, "label").and_then(text);
        let hidden = record_field(fields, "hidden").is_some_and(truth);
        let enabled = record_field(fields, "enabled").map_or(true, truth);
        let menu = record_field(fields, "menu").is_some_and(truth);
        specs.push((id, is_text, content, label, hidden, enabled, menu));
    }
    specs
}

fn parse_sections<'a>(value: Input<'a>) -> Option<(Vec<&'a str>, i64, Option<&'a str>, Option<Vec<String>>)> {
    let Input::Record(fields) = value else { return None };
    let Input::List(raw_titles) = record_field(fields, "titles")? else { return None };
    let titles: Vec<&'a str> = raw_titles.iter().copied().filter_map(text).collect();
    if titles.is_empty() {
        return None;
    }
    let raw_selected = record_field(fields, "selected").and_then(value_as_int).unwrap_or(0);
    let selected = raw_selected.clamp(0, (titles.len() as i64) - 1);
    let label = record_field(fields, "label").and_then(text);
    let ids = match record_field(fields, "ids") {
        Some(Input::List(items)) if items.len() == titles.len() => Some(items.iter().copied().map(value_text).collect()),
        _ => None,
    };
    Some((titles, selected, label, ids))
}

fn reselect_section(previous: &[&str], selected: i64, ids: &[&str]) -> i64 {
    if ids.is_empty() {
        return 0;
    }
    if selected < 0 || (selected as usize) >= previous.len() {
        return selected.max(0).min((ids.len() as i64) - 1);
    }
    for index in (0..=selected as usize).rev() {
        if let Some(found) = ids.iter().position(|&id| id == previous[index]) {
            return found as i64;
        }
    }
    (ids.len() as i64) - 1
}

fn validate_locale_fields(fields: &[&str]) -> Option<(String, String)> {
    let first = *fields.first()?;
    if fields.iter().all(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_alphanumeric())) {
        Some((first.to_ascii_lowercase(), fields.join("-")))
    } else {
        None
    }
}

fn parse_posix_locale(category: &str, env: &[(&str, &str)]) -> Option<(String, String)> {
    let name = ["LC_ALL", category, "LANG"]
        .iter()
        .find_map(|&key| env.iter().find(|&&(k, v)| k == key && !v.is_empty()).map(|&(_, v)| v))?;
    let (head, modifier) = match name.split_once('@') {
        Some((h, m)) => (h, Some(m)),
        None => (name, None),
    };
    let base = head.split('.').next().unwrap_or("");
    let mut fields: Vec<&str> = base.split('_').collect();
    if let Some(m) = modifier {
        let script = match m.to_ascii_lowercase().as_str() {
            "latin" | "iqtelif" => Some("Latn"),
            "cyrillic" => Some("Cyrl"),
            "devanagari" => Some("Deva"),
            _ => None,
        };
        if let Some(script) = script
            && !fields.is_empty()
        {
            fields.insert(1, script);
        }
    }
    validate_locale_fields(&fields)
}

fn parse_windows_locale(name: &str) -> Option<(String, String)> {
    let head = name.split('_').next().unwrap_or("");
    let fields: Vec<&str> = head.split('-').collect();
    validate_locale_fields(&fields)
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn format_swift_cgfloat(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}

fn inspect_axis(fixed: Option<f64>, maximum: Option<f64>) -> String {
    if let Some(v) = fixed {
        return if v.is_finite() { format!("fixed {}", format_swift_cgfloat(v)) } else { "fill".to_owned() };
    }
    if let Some(v) = maximum {
        return if v.is_finite() { format!("max {}", format_swift_cgfloat(v)) } else { "fill".to_owned() };
    }
    "content".to_owned()
}

fn inspect_hex(rgb: &[f64]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(1 + rgb.len() * 2);
    s.push('#');
    for &c in rgb {
        let byte = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        let _ = write!(s, "{byte:02X}");
    }
    s
}

fn push_json_num(out: &mut String, v: f64) {
    use std::fmt::Write;
    if v.is_finite() {
        let _ = write!(out, "{v}");
    } else {
        out.push('0');
    }
}

fn push_json_nums(out: &mut String, nums: &[f64]) {
    out.push('[');
    for (i, &n) in nums.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_json_num(out, n);
    }
    out.push(']');
}

fn inspect_element_json(args: &[Input<'_>]) -> Option<String> {
    let [
        question_in,
        Input::List(bounds_in),
        Input::List(frame_in),
        Input::Bool(own_hidden),
        Input::List(own_layout_in),
        Input::List(own_style_in),
        Input::List(text_in),
        Input::List(ancestors_in),
    ] = *args
    else {
        return None;
    };
    let question = optional_text(question_in)?;
    let q = question.unwrap_or("").to_lowercase();
    let color_q = q.contains("color") || q.contains("colour");
    let text_q = q.contains("truncat") || q.contains("clip");
    let position_q = q.contains("here") || q.contains("position") || q.contains("size");
    let all = !color_q && !text_q && !position_q;

    let read_rect = |items: &[Input<'_>]| -> Option<[f64; 4]> {
        let &[a, b, c, d] = items else { return None };
        Some([number(a)?, number(b)?, number(c)?, number(d)?])
    };
    let bounds = read_rect(bounds_in)?;
    let frame = read_rect(frame_in)?;

    let mut visible = rect_intersection(frame, bounds);
    let mut clipped: Vec<&str> = Vec::new();
    if !rect_contains(bounds, frame) {
        clipped.push("viewport");
    }
    let mut hidden = own_hidden;
    let mut containers: Vec<String> = Vec::new();
    let mut first_parent: Option<&str> = None;
    let max_containers = if position_q || text_q { 8 } else { 1 };

    for &entry in ancestors_in {
        let &[
            Input::Text(name),
            Input::Text(kind),
            Input::Bool(is_transparent),
            Input::Bool(anc_hidden),
            Input::Bool(clips),
            cx, cy, cw, ch,
            sw, sh,
            spacing,
            align,
            pt, pl, pb, pr,
            w, max_w, h, max_h,
        ] = list(entry)?
        else {
            return None;
        };
        hidden = hidden || anc_hidden;
        if clips {
            let clip = [number(cx)?, number(cy)?, number(cw)?, number(ch)?];
            if !rect_contains(clip, frame) {
                clipped.push(name);
            }
            visible = visible.and_then(|v| rect_intersection(v, clip));
        }
        if !is_transparent && containers.len() < max_containers {
            if first_parent.is_none() {
                first_parent = Some(name);
            }
            let mut c = String::from("{\"parent\":");
            push_json_str(&mut c, name);
            c.push_str(",\"kind\":");
            push_json_str(&mut c, kind);
            c.push_str(",\"size\":");
            push_json_nums(&mut c, &[number(sw)?, number(sh)?]);
            if let Some(gap) = optional_number(spacing)? {
                c.push_str(",\"spacing\":");
                push_json_num(&mut c, gap);
            }
            if let Some(al) = optional_text(align)? {
                c.push_str(",\"align\":");
                push_json_str(&mut c, al);
            }
            let pad = [number(pt)?, number(pl)?, number(pb)?, number(pr)?];
            if pad != [0.0; 4] {
                c.push_str(",\"padding\":");
                push_json_nums(&mut c, &pad);
            }
            let (wf, wm, hf, hm) = (optional_number(w)?, optional_number(max_w)?, optional_number(h)?, optional_number(max_h)?);
            if wf.is_some() || hf.is_some() {
                c.push_str(",\"frame\":[");
                push_json_str(&mut c, &inspect_axis(wf, wm));
                c.push(',');
                push_json_str(&mut c, &inspect_axis(hf, hm));
                c.push(']');
            }
            c.push('}');
            containers.push(c);
        }
    }

    let &[ow, omax_w, oh, omax_h, ogrow, opt, opl, opb, opr, ospacing, oalign, oalign_self] = own_layout_in else {
        return None;
    };
    let (ow, omax_w, oh, omax_h) = (optional_number(ow)?, optional_number(omax_w)?, optional_number(oh)?, optional_number(omax_h)?);
    let own_w_axis = inspect_axis(ow, omax_w);
    let own_h_axis = inspect_axis(oh, omax_h);

    let mut out = String::from("{");
    let mut first = true;
    let mut comma = |buf: &mut String| {
        if !first {
            buf.push(',');
        }
        first = false;
    };
    if !rect_intersects(bounds, frame) {
        comma(&mut out);
        out.push_str("\"offscreen\":true");
    }
    comma(&mut out);
    out.push_str("\"visible\":");
    out.push_str(if !hidden && visible.is_some_and(|v| !rect_is_empty(v)) { "true" } else { "false" });
    if !clipped.is_empty() {
        comma(&mut out);
        out.push_str("\"clippedBy\":[");
        for (i, name) in clipped.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            push_json_str(&mut out, name);
        }
        out.push(']');
    }
    if !color_q {
        comma(&mut out);
        out.push_str("\"layout\":{\"width\":");
        push_json_str(&mut out, &own_w_axis);
        out.push_str(",\"height\":");
        push_json_str(&mut out, &own_h_axis);
        let grow = number(ogrow)?;
        if grow > 0.0 {
            out.push_str(",\"grow\":");
            push_json_num(&mut out, grow);
        }
        let pad = [number(opt)?, number(opl)?, number(opb)?, number(opr)?];
        if pad != [0.0; 4] {
            out.push_str(",\"padding\":");
            push_json_nums(&mut out, &pad);
        }
        if let Some(gap) = optional_number(ospacing)? {
            out.push_str(",\"spacing\":");
            push_json_num(&mut out, gap);
        }
        if let Some(al) = optional_text(oalign)? {
            out.push_str(",\"align\":");
            push_json_str(&mut out, al);
        }
        if let Some(als) = optional_text(oalign_self)? {
            out.push_str(",\"alignSelf\":");
            push_json_str(&mut out, als);
        }
        if !containers.is_empty() {
            out.push_str(",\"containers\":[");
            out.push_str(&containers.join(","));
            out.push(']');
        }
        out.push('}');
    }

    let &[Input::List(inks), bw, op, cr] = own_style_in else { return None };
    let mut style_entries: Vec<String> = Vec::new();
    let mut color_froms: Vec<(&str, &str)> = Vec::new();
    if all || color_q {
        for &ink_entry in inks {
            let &[Input::Text(key), Input::List(rgb_in), Input::Text(from_desc)] = list(ink_entry)? else {
                return None;
            };
            let rgb: Option<Vec<f64>> = rgb_in.iter().copied().map(number).collect();
            let hex = inspect_hex(&rgb?);
            let mut kv = String::new();
            push_json_str(&mut kv, key);
            kv.push(':');
            push_json_str(&mut kv, &hex);
            style_entries.push(kv);
            let mut fk = String::new();
            push_json_str(&mut fk, &format!("{key}From"));
            fk.push(':');
            push_json_str(&mut fk, from_desc);
            style_entries.push(fk);
            color_froms.push((key, from_desc));
        }
        let border_w = number(bw)?;
        if border_w != 0.0 {
            let mut s = String::from("\"borderWidth\":");
            push_json_num(&mut s, border_w);
            style_entries.push(s);
        }
        let opacity = number(op)?;
        if opacity != 1.0 {
            let mut s = String::from("\"opacity\":");
            push_json_num(&mut s, opacity);
            style_entries.push(s);
        }
        let corner_r = number(cr)?;
        if corner_r != 0.0 {
            let mut s = String::from("\"cornerRadius\":");
            push_json_num(&mut s, corner_r);
            style_entries.push(s);
        }
    }

    let mut truncated = false;
    if !color_q && !text_in.is_empty() {
        let &[Input::Text(font), Input::Text(font_from), avail, line_lim, full_w, lines] = text_in else {
            return None;
        };
        let mut fe = String::from("\"font\":");
        push_json_str(&mut fe, font);
        style_entries.push(fe);
        let mut ffe = String::from("\"fontFrom\":");
        push_json_str(&mut ffe, font_from);
        style_entries.push(ffe);
        if let Some(full) = optional_number(full_w)? {
            let available = number(avail)?;
            let limit: i64 = integer(line_lim)?;
            let measured_lines: i64 = integer(lines)?;
            truncated = limit > 0 && (measured_lines > limit || (limit == 1 && full > available + 0.5));
            comma(&mut out);
            out.push_str("\"measurement\":{\"fullWidth\":");
            push_json_num(&mut out, full);
            out.push_str(",\"availableWidth\":");
            push_json_num(&mut out, available);
            out.push_str(&format!(",\"lines\":{limit},\"truncated\":{}}}", if truncated { "true" } else { "false" }));
        }
    }

    if let Some(q_raw) = question
        && !q_raw.is_empty()
    {
        let why = if text_q && truncated {
            Some("Text exceeds the available width at the configured line limit.".to_owned())
        } else if text_q {
            Some(if clipped.is_empty() {
                "No clipping or truncation detected.".to_owned()
            } else {
                format!("Clipped by {}", clipped.join(", "))
            })
        } else if color_q {
            let joined = ["foreground", "background", "tint", "borderColor"]
                .iter()
                .filter_map(|&k| color_froms.iter().find(|&&(ck, _)| ck == k).map(|&(_, f)| format!("{k} from {f}")))
                .collect::<Vec<_>>()
                .join(", ");
            Some(joined)
        } else if position_q {
            Some(format!("{own_w_axis} × {own_h_axis} in {}", first_parent.unwrap_or("viewport")))
        } else {
            None
        };
        if let Some(why) = why {
            comma(&mut out);
            out.push_str("\"why\":");
            push_json_str(&mut out, &why);
        }
    }

    if !style_entries.is_empty() {
        comma(&mut out);
        out.push_str("\"style\":{");
        out.push_str(&style_entries.join(","));
        out.push('}');
    }
    out.push('}');
    Some(out)
}

fn tree_hides(area: [f64; 4], node: Input<'_>) -> Option<bool> {
    if area[2] <= 0.0 || area[3] <= 0.0 {
        return Some(false);
    }
    let items = list(node)?;
    if items.len() != 14 {
        return None;
    }
    let Some(covers) = node_covers(items)? else {
        return Some(false);
    };
    let frame = [
        number(items[9])? - 0.5,
        number(items[10])? - 0.5,
        number(items[11])? + 1.0,
        number(items[12])? + 1.0,
    ];
    if !rect_contains(frame, area) {
        return Some(false);
    }
    if covers {
        return Some(true);
    }
    for &child in list(items[13])? {
        if tree_hides(area, child)? {
            return Some(true);
        }
    }
    Some(false)
}

pub(super) fn dispatch(args: &[Input<'_>]) -> Option<Vec<u8>> {
    let mut w = Writer(Vec::new());
    match *args {
        [
            Input::Text("windowLimits"),
            min_w,
            min_h,
            max_w,
            max_h,
            ratio_w,
            ratio_h,
            fx,
            fy,
            fw,
            fh,
            ref rest @ ..,
        ] => {
            let start = match *rest {
                [Input::Null] => None,
                [sx, sy, sw, sh] => Some([number(sx)?, number(sy)?, number(sw)?, number(sh)?]),
                _ => return None,
            };
            let settled = settled_window_frame(
                number(min_w)?,
                number(min_h)?,
                number(max_w)?,
                number(max_h)?,
                number(ratio_w)?,
                number(ratio_h)?,
                [number(fx)?, number(fy)?, number(fw)?, number(fh)?],
                start,
            );
            w.floats(&settled)?;
        }
        [Input::Text("windowsShare"), Input::Text("standardize"), Input::Text(path)] => {
            match standardize_share(path) {
                Some(result) => {
                    w.byte(1)?;
                    w.string(&result)?;
                }
                None => w.byte(0)?,
            }
        }
        [
            Input::Text("windowsShare"),
            Input::Text("resolve"),
            Input::Text(path),
            Input::Text(target),
            Input::Text(network),
        ] => {
            w.string(&resolve_share(path, target, network))?;
        }
        [Input::Text("codeCells"), count, width, height] => {
            let count: i64 = integer(count)?;
            let n = count as f64;
            let total = n * 40.0 + (n - 1.0).max(0.0) * 8.0 + 20.0;
            let ox = ((number(width)? - total) / 2.0).round() + 10.0;
            let oy = ((number(height)? - 40.0) / 2.0).round();
            w.floats(&[ox, oy])?;
        }
        [Input::Text("codeCellAt"), count, ox, oy, px, py] => {
            let count: i64 = integer(count)?;
            let (ox, oy, px, py) = (number(ox)?, number(oy)?, number(px)?, number(py)?);
            let found = if count > 0 && py >= oy && py < oy + 40.0 {
                (0..count).find(|&i| {
                    let x0 = ox + (i as f64) * 48.0;
                    px >= x0 && px < x0 + 40.0
                })
            } else {
                None
            };
            match found {
                Some(index) => {
                    w.byte(1)?;
                    w.u32(index as u32)?;
                }
                None => w.byte(0)?,
            }
        }
        [Input::Text("codeDigits"), Input::Text(value)] => {
            let digits = decimal_digits(value);
            w.count(digits.len())?;
            w.put(&digits)?;
        }
        [Input::Text("codeSanitize"), Input::Text(value), limit] => {
            let limit = integer::<i64>(limit)?.max(0) as usize;
            let clean: String = decimal_digits(value)
                .into_iter()
                .take(limit)
                .map(|d| (b'0' + d) as char)
                .collect();
            w.string(&clean)?;
        }
        [
            Input::Text("spokenHeadings"),
            Input::List(raw_labels),
            Input::List(raw_candidates),
        ] => {
            let labels: Option<Vec<&str>> = raw_labels.iter().copied().map(text).collect();
            let labels = labels?;
            let mut candidates = Vec::with_capacity(raw_candidates.len());
            for &entry in raw_candidates {
                let &[idx, control, title] = list(entry)? else { return None };
                candidates.push((integer::<usize>(idx)?, integer::<i64>(control)?, text(title)?));
            }
            let headings = spoken_headings(&labels, &candidates);
            w.count(headings.len())?;
            for (control, heading) in headings {
                w.u64(control as u64)?;
                w.string(&heading)?;
            }
        }
        [Input::Text("windowCoverNode"), ref rest @ ..] => {
            match node_covers(rest)? {
                None => w.byte(0)?,
                Some(false) => w.byte(1)?,
                Some(true) => w.byte(2)?,
            }
        }
        [Input::Text("windowCover"), ax, ay, aw, ah, root] => {
            let hides = tree_hides([number(ax)?, number(ay)?, number(aw)?, number(ah)?], root)?;
            w.byte(u8::from(hides))?;
        }
        [Input::Text("mediaSource"), Input::Text(raw)] => {
            let Some(source) = MediaSource::read(raw) else {
                w.byte(0)?;
                return Some(w.0);
            };
            w.byte(1)?;
            w.string(source.kind())?;
            w.string(source.name())?;
            let bits = u8::from(source.is_data())
                | (u8::from(source.has("loop")) << 1)
                | (u8::from(source.has("once")) << 2)
                | (u8::from(source.has("still")) << 3)
                | (u8::from(source.has("last")) << 4)
                | (u8::from(!source.has("paused")) << 5)
                | (u8::from(!source.has("manual")) << 6);
            w.byte(bits)?;
            w.count(source.flags().len())?;
            for &flag in source.flags() {
                w.string(flag)?;
            }
            match source.from() {
                Some(v) => {
                    w.byte(1)?;
                    w.u64(v as u64)?;
                }
                None => w.byte(0)?,
            }
            match source.to() {
                Some(v) => {
                    w.byte(1)?;
                    w.u64(v as u64)?;
                }
                None => w.byte(0)?,
            }
            match source.replay() {
                Some(v) => {
                    w.byte(1)?;
                    w.string(v)?;
                }
                None => w.byte(0)?,
            }
            w.count(source.triggers().len())?;
            for &frame in source.triggers() {
                w.u64(frame as u64)?;
            }
        }
        [
            Input::Text("elementReach"),
            bx, by, bw, bh,
            ex, ey, ew, eh,
            Input::Bool(own_hidden),
            Input::Bool(disabled),
            Input::Bool(responds),
            Input::Text(outside_advice),
            Input::Text(clipped_advice),
            Input::List(raw_ancestors),
        ] => {
            let mut ancestors = Vec::with_capacity(raw_ancestors.len());
            for &entry in raw_ancestors {
                let &[Input::Text(id), Input::Bool(hidden), Input::Bool(clips), Input::Bool(is_scroll), fx, fy, fw, fh] = list(entry)? else {
                    return None;
                };
                ancestors.push((id, hidden, clips, is_scroll, [number(fx)?, number(fy)?, number(fw)?, number(fh)?]));
            }
            let (visible, obs_kind, obs_detail, hidden_reason, tap_problem) = element_reach(
                [number(bx)?, number(by)?, number(bw)?, number(bh)?],
                [number(ex)?, number(ey)?, number(ew)?, number(eh)?],
                own_hidden,
                disabled,
                responds,
                outside_advice,
                clipped_advice,
                &ancestors,
            );
            match visible {
                Some(r) => {
                    w.byte(1)?;
                    w.floats(&r)?;
                }
                None => w.byte(0)?,
            }
            w.byte(obs_kind)?;
            w.string(&obs_detail)?;
            match hidden_reason {
                Some(s) => {
                    w.byte(1)?;
                    w.string(&s)?;
                }
                None => w.byte(0)?,
            }
            match tap_problem {
                Some(s) => {
                    w.byte(1)?;
                    w.string(&s)?;
                }
                None => w.byte(0)?,
            }
        }
        [Input::Text("captureKeys"), kind, Input::Bool(include_corner_curve)] => {
            let keys = capture_keys(integer(kind)?, include_corner_curve)?;
            w.count(keys.len())?;
            for key in keys {
                w.string(key)?;
            }
        }
        [Input::Text("captureCanvas"), Input::Text("pixelSize"), width, height, scale] => {
            let scale = number(scale)?;
            w.u64(exact_pixel_side(number(width)?, scale) as u64)?;
            w.u64(exact_pixel_side(number(height)?, scale) as u64)?;
        }
        [Input::Text("captureCanvas"), Input::Text("holderFrame"), pw, ph, scale] => {
            let scale = number(scale)?;
            w.floats(&[0.0, 0.0, (integer::<i64>(pw)? as f64) / scale, (integer::<i64>(ph)? as f64) / scale])?;
        }
        [
            Input::Text("captureTraversal"),
            Input::Text("stop"),
            Input::Bool(reached),
            Input::Bool(is_stop),
        ] => {
            let stop = reached || is_stop;
            w.byte(u8::from(stop))?;
        }
        [
            Input::Text("captureTraversal"),
            Input::Text("excludes"),
            Input::Bool(is_hidden),
            Input::Bool(is_skipped),
            Input::Bool(is_ancestor),
            bx, by, bw, bh,
            Input::Bool(masks_to_bounds),
            Input::Bool(has_sublayers),
            ref clip @ ..,
        ] => {
            let local_clip = match *clip {
                [Input::Null] => None,
                [cx, cy, cw, ch] => Some([number(cx)?, number(cy)?, number(cw)?, number(ch)?]),
                _ => return None,
            };
            let skip = capture_excludes(
                is_hidden,
                is_skipped,
                is_ancestor,
                [number(bx)?, number(by)?, number(bw)?, number(bh)?],
                masks_to_bounds,
                has_sublayers,
                local_clip,
            );
            w.byte(u8::from(skip))?;
        }
        [Input::Text("themeFonts"), Input::Text("styles")] => {
            w.count(THEME_FONT_STYLES.len())?;
            for &(name, size, weight) in THEME_FONT_STYLES {
                w.string(name)?;
                w.floats(&[size])?;
                w.string(weight)?;
            }
        }
        [Input::Text("themeFonts"), Input::Text("style"), style, size, weight, Input::List(raw_styles)] => {
            let mut styles = Vec::with_capacity(raw_styles.len());
            for &entry in raw_styles {
                let &[Input::Text(name), sz, Input::Text(wt)] = list(entry)? else { return None };
                styles.push((name, number(sz)?, wt));
            }
            let (out_size, out_weight) = theme_font_style(optional_text(style)?, optional_number(size)?, optional_text(weight)?, &styles);
            w.floats(&[out_size])?;
            w.string(out_weight)?;
        }
        [Input::Text("themeFonts"), Input::Text("source"), Input::Bool(digits), Input::Bool(monospaced), design] => {
            w.byte(theme_font_source(digits, monospaced, optional_text(design)?))?;
        }
        [Input::Text("themeFonts"), Input::Text("design"), design] => {
            match optional_text(design)?.filter(|&d| d != "app") {
                Some(d) => {
                    w.byte(1)?;
                    w.string(d)?;
                }
                None => w.byte(0)?,
            }
        }
        [
            Input::Text("themeFonts"),
            Input::Text("native"),
            style,
            Input::Bool(digits),
            Input::Bool(monospaced),
            design,
            features,
            weight,
            size,
            Input::List(raw_fonts),
        ] => {
            let mut fonts = Vec::with_capacity(raw_fonts.len());
            for &entry in raw_fonts {
                let &[Input::Text(k), sz] = list(entry)? else { return None };
                fonts.push((k, number(sz)?));
            }
            match theme_font_native(
                optional_text(style)?,
                digits,
                monospaced,
                optional_text(design)?,
                integer(features)?,
                optional_text(weight)?,
                optional_number(size)?,
                &fonts,
            ) {
                Some(key) => {
                    w.byte(1)?;
                    w.string(key)?;
                }
                None => w.byte(0)?,
            }
        }
        [Input::Text("themeFonts"), Input::Text("isFixedPitch"), Input::Text(name)] => {
            let low = name.to_lowercase();
            let fixed = ["mono", "menlo", "courier"].iter().any(|needle| low.contains(needle));
            w.byte(u8::from(fixed))?;
        }
        [Input::Text("themeFonts"), Input::Text("faceName"), Input::Text(family), Input::List(raw_styles), Input::Bool(italic)] => {
            let mut styles = Vec::with_capacity(raw_styles.len());
            for &entry in raw_styles {
                let &[Input::Bool(ok), Input::Text(name)] = list(entry)? else { return None };
                styles.push((ok, name));
            }
            w.string(&theme_font_face_name(family, &styles, italic))?;
        }
        [Input::Text("chrome"), Input::Text("barButtons"), value] => {
            let specs = parse_bar_buttons(value);
            w.count(specs.len())?;
            for (id, is_text, content, label, hidden, enabled, menu) in specs {
                w.string(&id)?;
                let bits = u8::from(is_text)
                    | (u8::from(hidden) << 1)
                    | (u8::from(enabled) << 2)
                    | (u8::from(menu) << 3)
                    | (u8::from(label.is_some()) << 4);
                w.byte(bits)?;
                w.string(content)?;
                if let Some(label) = label {
                    w.string(label)?;
                }
            }
        }
        [Input::Text("chrome"), Input::Text("sections"), value] => {
            match parse_sections(value) {
                None => w.byte(0)?,
                Some((titles, selected, label, ids)) => {
                    w.byte(1)?;
                    w.count(titles.len())?;
                    for title in titles {
                        w.string(title)?;
                    }
                    w.u64(selected as u64)?;
                    match label {
                        Some(label) => {
                            w.byte(1)?;
                            w.string(label)?;
                        }
                        None => w.byte(0)?,
                    }
                    match ids {
                        Some(ids) => {
                            w.byte(1)?;
                            w.count(ids.len())?;
                            for id in ids {
                                w.string(&id)?;
                            }
                        }
                        None => w.byte(0)?,
                    }
                }
            }
        }
        [Input::Text("chrome"), Input::Text("reselect"), Input::List(prev), sel, Input::List(ids)] => {
            let prev_s: Option<Vec<&str>> = prev.iter().copied().map(text).collect();
            let ids_s: Option<Vec<&str>> = ids.iter().copied().map(text).collect();
            w.u64(reselect_section(&prev_s?, integer(sel)?, &ids_s?) as u64)?;
        }
        [Input::Text("systemLocale"), Input::Text("posix"), Input::Text(category), Input::List(pairs)] => {
            let mut env = Vec::with_capacity(pairs.len());
            for &entry in pairs {
                let &[Input::Text(k), Input::Text(v)] = list(entry)? else { return None };
                env.push((k, v));
            }
            match parse_posix_locale(category, &env) {
                Some((lang, id)) => {
                    w.byte(1)?;
                    w.string(&lang)?;
                    w.string(&id)?;
                }
                None => w.byte(0)?,
            }
        }
        [Input::Text("systemLocale"), Input::Text("windows"), Input::Text(name)] => {
            match parse_windows_locale(name) {
                Some((lang, id)) => {
                    w.byte(1)?;
                    w.string(&lang)?;
                    w.string(&id)?;
                }
                None => w.byte(0)?,
            }
        }
        [Input::Text("inspectElement"), ref rest @ ..] => {
            w.string(&inspect_element_json(rest)?)?;
        }
        _ => return None,
    }
    Some(w.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(
        min: [f64; 2],
        max: [f64; 2],
        ratio: [f64; 2],
        frame: [f64; 4],
        start: Option<[f64; 4]>,
    ) -> [f64; 4] {
        let mut args = vec![
            Input::Text("windowLimits"),
            Input::Double(min[0]),
            Input::Double(min[1]),
            Input::Double(max[0]),
            Input::Double(max[1]),
            Input::Double(ratio[0]),
            Input::Double(ratio[1]),
            Input::Double(frame[0]),
            Input::Double(frame[1]),
            Input::Double(frame[2]),
            Input::Double(frame[3]),
        ];
        match start {
            None => args.push(Input::Null),
            Some(s) => args.extend(s.map(Input::Double)),
        }
        let out = dispatch(&args).unwrap();
        let nums: Vec<f64> = out.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
        [nums[0], nums[1], nums[2], nums[3]]
    }

    #[test]
    fn window_limits_each_side_stays_between_its_limits() {
        let start = Some([100.0, 50.0, 300.0, 200.0]);
        let inf = [f64::INFINITY, f64::INFINITY];
        for frame in [[0.0, 0.0, 5000.0, 1.0], [100.0, 50.0, 1.0, 4000.0]] {
            assert_eq!(settle([0.0, 0.0], inf, [0.0, 0.0], frame, start), frame);
        }
        for (given, expected) in [
            ([100.0, 50.0, 120.0, 1200.0], [100.0, 50.0, 250.0, 900.0]),
            ([100.0, 50.0, 1200.0, 90.0], [100.0, 50.0, 1000.0, 200.0]),
            ([100.0, 50.0, 300.0, 200.0], [100.0, 50.0, 300.0, 200.0]),
        ] {
            assert_eq!(settle([250.0, 200.0], [1000.0, 900.0], [0.0, 0.0], given, start), expected);
        }
    }

    #[test]
    fn window_limits_unpulled_edge_stays_and_proportions_follow_dominant_side() {
        let start = Some([100.0, 50.0, 300.0, 200.0]);
        let inf = [f64::INFINITY, f64::INFINITY];
        for (given, expected) in [
            ([300.0, 50.0, 100.0, 200.0], [150.0, 50.0, 250.0, 200.0]),
            ([100.0, 200.0, 300.0, 50.0], [100.0, 100.0, 300.0, 150.0]),
            ([20.0, 90.0, 100.0, 50.0], [20.0, 90.0, 250.0, 150.0]),
        ] {
            assert_eq!(settle([250.0, 150.0], inf, [0.0, 0.0], given, start), expected);
        }
        let s16 = Some([0.0, 0.0, 320.0, 180.0]);
        for (given, expected) in [
            ([0.0, 0.0, 640.0, 180.0], [0.0, 0.0, 640.0, 360.0]),
            ([0.0, 0.0, 320.0, 90.0], [0.0, 0.0, 160.0, 90.0]),
            ([0.0, 0.0, 640.0, 200.0], [0.0, 0.0, 640.0, 360.0]),
        ] {
            assert_eq!(settle([0.0, 0.0], inf, [16.0, 9.0], given, s16), expected);
        }
        let s2 = Some([0.0, 0.0, 300.0, 150.0]);
        for (given, expected) in [
            ([0.0, 0.0, 700.0, 200.0], [0.0, 0.0, 400.0, 200.0]),
            ([0.0, 0.0, 60.0, 100.0], [0.0, 0.0, 200.0, 100.0]),
        ] {
            assert_eq!(settle([100.0, 100.0], [400.0, 400.0], [2.0, 1.0], given, s2), expected);
        }
    }

    #[test]
    fn window_limits_opposite_corner_scales_rounding_bounds_and_idempotence() {
        let inf = [f64::INFINITY, f64::INFINITY];
        for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            let side = |pixels: i32| f64::from(pixels as f32 / scale);
            for place in (101..900).step_by(37) {
                let start = [side(place), side(place + 13), side(640), side(360)];
                let (right, bottom) = (place + 640, place + 373);
                for (dx, dy) in [(-80, -3), (-7, -60), (90, 11), (33, 70), (-200, -190), (1, -90), (-1, 90)] {
                    let (left, top) = (place + dx, place + 13 + dy);
                    let pulled = settle([160.0, 90.0], [1280.0, 1280.0], [16.0, 9.0], [side(left), side(top), side(right - left), side(bottom - top)], Some(start));
                    assert!(((pulled[0] + pulled[2]) - (start[0] + start[2])).abs() <= 0.01);
                    assert!(((pulled[1] + pulled[3]) - (start[1] + start[3])).abs() <= 0.01);
                    let other = settle([160.0, 90.0], [1280.0, 1280.0], [16.0, 9.0], [start[0], start[1], side(640 + dx), side(360 + dy)], Some(start));
                    assert_eq!([other[0], other[1]], [start[0], start[1]]);
                }
            }
        }
        for (given, expected) in [
            ([960.0, 0.0, 960.0, 1040.0], [960.0, 0.0, 960.0, 540.0]),
            ([0.0, 520.0, 1920.0, 520.0], [0.0, 520.0, 924.0, 520.0]),
            ([5.0, 5.0, 100.0, 700.0], [5.0, 5.0, 160.0, 90.0]),
        ] {
            assert_eq!(settle([160.0, 90.0], inf, [16.0, 9.0], given, None), expected);
        }
        let ratio = 16.0 / 9.0;
        let start = [100.0, 50.0, 300.0, 200.0];
        for width in 162..=1280 {
            let height = (f64::from(width) / ratio).floor();
            for (w, h) in [(f64::from(width), height), ((height * ratio).floor(), height)] {
                if w >= 160.0 && h >= 90.0 {
                    let frame = [100.0, 50.0, w, h];
                    assert_eq!(settle([160.0, 90.0], inf, [16.0, 9.0], frame, None), frame);
                    assert_eq!(settle([160.0, 90.0], inf, [16.0, 9.0], frame, Some(start)), frame);
                }
            }
        }
        for s in [None, Some([0.0, 0.0, 300.0, 200.0])] {
            for (w, h) in [(160.0, 89.0), (159.0, 90.0), (159.0, 89.0)] {
                assert_eq!(settle([160.0, 90.0], [480.0, 480.0], [16.0, 9.0], [0.0, 0.0, w, h], s), [0.0, 0.0, 160.0, 90.0]);
            }
        }
        assert_eq!(settle([160.0, 90.0], [480.0, 480.0], [16.0, 9.0], [0.0, 0.0, 481.0, 270.0], None), [0.0, 0.0, 480.0, 270.0]);
        let s320 = Some([0.0, 0.0, 320.0, 180.0]);
        for width in 100..=700 {
            let once = settle([0.0, 0.0], inf, [16.0, 9.0], [0.0, 0.0, f64::from(width), 180.0], s320);
            assert_eq!(settle([0.0, 0.0], inf, [16.0, 9.0], once, s320), once);
            assert_eq!(settle([0.0, 0.0], inf, [16.0, 9.0], once, Some(once)), once);
        }
    }

    #[test]
    fn windows_share_standardizes_dots_and_resolves_server_paths() {
        for (path, expected) in [
            ("//server/share/Loom/pages/../parts.loom", "//server/share/Loom/parts.loom"),
            ("//server/share/./Loom//parts.loom", "//server/share/Loom/parts.loom"),
            ("//server/share/Loom/../../../parts.loom", "//server/share/parts.loom"),
            ("//wsl.localhost/Ubuntu/home/ada/a.loom", "//wsl.localhost/Ubuntu/home/ada/a.loom"),
        ] {
            assert_eq!(standardize_share(path).as_deref(), Some(expected));
        }
        for path in ["C:/Loom/../a.loom", "/Loom/a.loom", "a.loom", ""] {
            assert_eq!(standardize_share(path), None);
        }
        for (path, target, expected) in [
            ("//server/share/a.loom", "C:/work/UNC/server/share/a.loom", "//server/share/a.loom"),
            ("Z:/a.loom", "C:/work/UNC/server/share/a.loom", "//server/share/a.loom"),
            ("//server/share/new.loom", "/server/share/new.loom", "//server/share/new.loom"),
            ("C:/link/a.loom", "C:/Loom/a.loom", "C:/Loom/a.loom"),
            ("C:/work/UNC/Loom/a.loom", "C:/work/UNC/Loom/a.loom", "C:/work/UNC/Loom/a.loom"),
        ] {
            assert_eq!(resolve_share(path, target, "C:/work/UNC"), expected);
        }
    }

    #[test]
    fn code_entry_cells_center_hit_test_and_filter_decimal_digits() {
        let origin = dispatch(&[Input::Text("codeCells"), Input::Int(5), Input::Double(300.0), Input::Double(61.0)]).unwrap();
        let ox = f64::from_le_bytes(origin[0..8].try_into().unwrap());
        let oy = f64::from_le_bytes(origin[8..16].try_into().unwrap());
        assert_eq!((ox, oy), (34.0, 11.0));
        assert_eq!(ox + 4.0 * 48.0, 226.0);
        let one = dispatch(&[Input::Text("codeCells"), Input::Int(1), Input::Double(60.0), Input::Double(40.0)]).unwrap();
        assert_eq!(f64::from_le_bytes(one[0..8].try_into().unwrap()), 10.0);
        assert_eq!(f64::from_le_bytes(one[8..16].try_into().unwrap()), 0.0);
        let hit = |count, x0, y0, px, py| -> Option<u32> {
            let out = dispatch(&[Input::Text("codeCellAt"), Input::Int(count), Input::Double(x0), Input::Double(y0), Input::Double(px), Input::Double(py)]).unwrap();
            (out[0] == 1).then(|| u32::from_le_bytes(out[1..5].try_into().unwrap()))
        };
        assert_eq!(hit(5, ox, oy, 34.0, 11.0), Some(0));
        assert_eq!(hit(5, ox, oy, 74.0, 11.0), None);
        assert_eq!(hit(5, ox, oy, 265.0, 50.0), Some(4));
        assert_eq!(hit(5, ox, oy, 34.0, 51.0), None);
        assert_eq!(hit(0, 10.0, 0.0, 30.0, 20.0), None);
        assert_eq!(decimal_digits("+7 (9٣)-x"), vec![7, 9, 3]);
        assert_eq!(decimal_digits("十1百2万3"), vec![1, 2, 3]);
        assert_eq!(decimal_digits("⑩Ⅻ²①4"), vec![4]);
        assert_eq!(decimal_digits("１٢۳४5"), vec![1, 2, 3, 4, 5]);
        let sanitized = dispatch(&[Input::Text("codeSanitize"), Input::Text("a1b2c3d4e5"), Input::Int(4)]).unwrap();
        assert_eq!(&sanitized[4..], b"1234");
    }

    #[test]
    fn spoken_headings_pair_repeated_controls_and_title_case_capitals() {
        assert_eq!(
            spoken_headings(&["Edit", "Edit", "Done"], &[(0, 1, "Sound"), (1, 3, "Photos"), (2, 5, "Finish")]),
            vec![(1, "Sound".into()), (3, "Photos".into())]
        );
        assert_eq!(spoken_headings(&["Edit", "Edit"], &[(0, 1, "Sound")]), vec![(1, "Sound".into())]);
        assert_eq!(spoken_headings(&["Edit", "Edit", "Edit"], &[(0, 1, "Sound")]), vec![(1, "Sound".into())]);
        assert_eq!(spoken_headings(&["Edit", "Edit"], &[]), vec![]);
        assert_eq!(
            spoken_headings(&["Edit", "Edit", "Edit"], &[(0, 1, "SOUND AND HAPTICS"), (1, 3, "macOS 15"), (2, 5, "2")]),
            vec![(1, "Sound And Haptics".into()), (3, "macOS 15".into()), (5, "2".into())]
        );
        assert_eq!(spoken_headings(&["", ""], &[(0, 1, "Sound"), (1, 3, "Photos")]), vec![]);
        assert_eq!(spoken_headings(&["Edit", "Edit", "Edit"], &[(0, 1, ""), (2, 5, "Photos")]), vec![(5, "Photos".into())]);
    }

    #[test]
    fn window_cover_only_hides_when_opaque_unclipped_and_covering_area() {
        let area = [0.0, 0.0, 300.0, 200.0];
        fn leaf<'a>(hidden: bool, opacity: f64, radius: f64, rot: f64, scale: f64, bg_alpha: f64, mat: &'a str, frame: [f64; 4]) -> Vec<Input<'a>> {
            vec![
                Input::Bool(hidden), Input::Double(opacity), Input::Double(radius),
                Input::Bool(false), Input::Bool(false), Input::Double(rot), Input::Double(scale),
                Input::Double(bg_alpha), Input::Text(mat),
                Input::Double(frame[0]), Input::Double(frame[1]), Input::Double(frame[2]), Input::Double(frame[3]),
                Input::List(&[]),
            ]
        }
        for (bg_alpha, mat) in [(1.0, ""), (0.0, "ultraDark")] {
            let solid = leaf(false, 1.0, 0.0, 0.0, 1.0, bg_alpha, mat, area);
            assert_eq!(tree_hides(area, Input::List(&solid)), Some(true));
            let child = [Input::List(&solid)];
            let wrap = [
                Input::Bool(false), Input::Double(1.0), Input::Double(0.0), Input::Bool(false), Input::Bool(false),
                Input::Double(0.0), Input::Double(1.0), Input::Double(0.0), Input::Text(""),
                Input::Double(0.0), Input::Double(0.0), Input::Double(300.0), Input::Double(200.0), Input::List(&child),
            ];
            assert_eq!(tree_hides(area, Input::List(&wrap)), Some(true));
            for (h, op, rad, rot, sc) in [
                (false, 0.99, 0.0, 0.0, 1.0),
                (false, 1.0, 20.0, 0.0, 1.0),
                (true, 1.0, 0.0, 0.0, 1.0),
                (false, 1.0, 0.0, 0.0, 0.9),
                (false, 1.0, 0.0, 3.0, 1.0),
            ] {
                let open = leaf(h, op, rad, rot, sc, bg_alpha, mat, area);
                assert_eq!(tree_hides(area, Input::List(&open)), Some(false));
                let wrap_open = [
                    Input::Bool(h), Input::Double(op), Input::Double(rad), Input::Bool(false), Input::Bool(false),
                    Input::Double(rot), Input::Double(sc), Input::Double(0.0), Input::Text(""),
                    Input::Double(0.0), Input::Double(0.0), Input::Double(300.0), Input::Double(200.0), Input::List(&child),
                ];
                assert_eq!(tree_hides(area, Input::List(&wrap_open)), Some(false));
            }
            let half = leaf(false, 1.0, 0.0, 0.0, 1.0, bg_alpha, mat, [0.0, 0.0, 300.0, 100.0]);
            assert_eq!(tree_hides(area, Input::List(&half)), Some(false));
        }
        for (bg_alpha, mat) in [(0.0, ""), (0.5, ""), (0.0, "window"), (0.0, "light"), (0.0, "dark")] {
            let open = leaf(false, 1.0, 0.0, 0.0, 1.0, bg_alpha, mat, area);
            assert_eq!(tree_hides(area, Input::List(&open)), Some(false));
        }
    }

    #[test]
    fn element_reach_reports_visibility_obstacles_hidden_reasons_and_tap_problems() {
        let bounds = [0.0, 0.0, 300.0, 200.0];
        let (v, o, _, r, _) = element_reach(bounds, [10.0, 10.0, 20.0, 20.0], false, false, true, "scroll", "scroll inside", &[("list", false, true, true, bounds)]);
        assert_eq!((v, o, r), (Some([10.0, 10.0, 20.0, 20.0]), 0, None));
        let (v, _, _, _, _) = element_reach(bounds, [10.0, 90.0, 20.0, 40.0], false, false, true, "scroll", "scroll inside", &[("list", false, true, true, [0.0, 0.0, 100.0, 100.0])]);
        assert_eq!(v, Some([10.0, 90.0, 20.0, 10.0]));
        let (v, o, d, r, _) = element_reach(bounds, bounds, false, false, true, "scroll", "scroll inside", &[("box", true, false, false, bounds)]);
        assert_eq!((v, o, d.as_str(), r.as_deref()), (None, 1, "#box", Some("#box around it is hidden or fully transparent")));
        let (_, o, d, _, _) = element_reach(bounds, bounds, false, false, true, "scroll", "scroll inside", &[("", true, false, false, bounds)]);
        assert_eq!((o, d.as_str()), (1, "a view"));
        let (_, o, d, r, _) = element_reach(bounds, bounds, true, false, true, "scroll", "scroll inside", &[]);
        assert_eq!((o, d.as_str(), r.as_deref()), (1, "", Some("it is hidden or fully transparent")));
        let (_, _, _, r, _) = element_reach(bounds, [5.0, 6.0, 0.0, 9.0], false, false, true, "scroll", "scroll inside", &[]);
        assert_eq!(r.as_deref(), Some("it has no size (x 5, y 6, 0×9)"));
        let (_, _, _, r, _) = element_reach(bounds, [0.0, 900.0, 30.0, 20.0], false, false, true, "scroll", "scroll inside", &[]);
        assert_eq!(r.as_deref(), Some("it is outside the 300×200 viewport (x 0, y 900, 30×20); scroll"));
        let (_, _, _, r, _) = element_reach(bounds, [0.0, 1e300, 30.0, 20.0], false, false, true, "scroll", "scroll inside", &[]);
        assert_eq!(r.as_deref(), Some("it is outside the 300×200 viewport (x 0, y 1000000, 30×20); scroll"));
        let (_, o, d, _, _) = element_reach(
            bounds,
            [0.0, 150.0, 10.0, 10.0],
            false,
            false,
            true,
            "scroll",
            "scroll inside",
            &[("box", false, true, false, [0.0, 0.0, 50.0, 50.0]), ("list", false, true, true, [0.0, 0.0, 100.0, 100.0])],
        );
        assert_eq!((o, d.as_str()), (4, "#box"));
        let (_, _, _, r, _) = element_reach(
            bounds,
            [0.0, 150.0, 10.0, 10.0],
            false,
            false,
            true,
            "scroll",
            "scroll inside",
            &[("", false, false, false, [0.0, 0.0, 50.0, 50.0]), ("list", false, true, true, [0.0, 0.0, 100.0, 100.0])],
        );
        assert_eq!(r.as_deref(), Some("it is clipped by #list (x 0, y 150, 10×10); scroll inside"));
        let (_, o, _, r, _) = element_reach(
            bounds,
            [0.0, 40.0, 10.0, 40.0],
            false,
            false,
            true,
            "scroll",
            "scroll inside",
            &[("box", false, true, false, [0.0, 0.0, 50.0, 50.0]), ("list", false, true, true, [0.0, 60.0, 100.0, 40.0])],
        );
        assert_eq!((o, r.as_deref()), (5, Some("it is not visible (x 0, y 40, 10×40)")));
        let (_, _, _, _, tp) = element_reach(bounds, bounds, false, false, true, "scroll", "scroll inside", &[]);
        assert_eq!(tp, None);
        let (_, _, _, _, tp) = element_reach(bounds, bounds, false, false, false, "scroll", "scroll inside", &[]);
        assert!(tp.as_deref().unwrap().starts_with("it does not respond to taps"));
        let (_, _, _, _, tp) = element_reach(bounds, bounds, false, true, false, "scroll", "scroll inside", &[]);
        assert_eq!(tp, None);
        let (_, _, _, _, tp) = element_reach(bounds, bounds, true, false, true, "scroll", "scroll inside", &[]);
        assert_eq!(tp.as_deref(), Some("it is hidden or fully transparent"));
    }

    #[test]
    fn capture_state_keys_traversal_and_canvas_geometry_match_limits() {
        let plain = capture_keys(0, false).unwrap();
        assert_eq!(plain, PLAIN_CAPTURE_KEYS);
        assert!(!plain.contains(&"cornerCurve"));
        let plain_curve = capture_keys(0, true).unwrap();
        assert!(plain_curve.contains(&"cornerCurve"));
        assert_eq!(plain_curve.len(), PLAIN_CAPTURE_KEYS.len() + 1);
        let shape = capture_keys(1, true).unwrap();
        assert!(shape.contains(&"path") && shape.contains(&"lineDashPhase") && !shape.contains(&"locations"));
        let gradient = capture_keys(2, true).unwrap();
        assert!(gradient.contains(&"colors") && gradient.contains(&"locations") && !gradient.contains(&"path"));
        assert_eq!(dispatch(&[Input::Text("captureTraversal"), Input::Text("stop"), Input::Bool(false), Input::Bool(false)]), Some(vec![0]));
        assert_eq!(dispatch(&[Input::Text("captureTraversal"), Input::Text("stop"), Input::Bool(false), Input::Bool(true)]), Some(vec![1]));
        assert_eq!(dispatch(&[Input::Text("captureTraversal"), Input::Text("stop"), Input::Bool(true), Input::Bool(false)]), Some(vec![1]));
        let clip = Some([0.0, 0.0, 100.0, 100.0]);
        let near = [0.0, 0.0, 20.0, 20.0];
        let far = [500.0, 500.0, 20.0, 20.0];
        assert!(capture_excludes(true, false, false, near, false, false, clip));
        assert!(capture_excludes(false, true, false, near, false, false, clip));
        assert!(!capture_excludes(false, false, true, far, true, false, clip));
        assert!(capture_excludes(false, false, false, far, false, false, clip));
        assert!(!capture_excludes(false, false, false, far, false, true, clip));
        assert!(capture_excludes(false, false, false, far, true, true, clip));
        assert!(!capture_excludes(false, false, false, [150.0, 0.0, 20.0, 20.0], true, false, clip));
        assert!(!capture_excludes(false, false, false, far, true, false, None));
        assert_eq!((exact_pixel_side(40.2, 2.0), exact_pixel_side(19.1, 2.0)), (81, 39));
        let holder = dispatch(&[Input::Text("captureCanvas"), Input::Text("holderFrame"), Input::Int(80), Input::Int(40), Input::Double(2.0)]).unwrap();
        let h: Vec<f64> = holder.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(h, vec![0.0, 0.0, 40.0, 20.0]);
        let lower = i64::MIN as f64;
        for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX, -lower, lower.next_down()] {
            assert_eq!(exact_pixel_side(invalid, 1.0), 0);
        }
        assert_eq!((exact_pixel_side(f64::MAX, 2.0), exact_pixel_side(7.25, 2.0)), (0, 15));
        let upper = (-lower).next_down();
        assert_eq!((exact_pixel_side(lower, 1.0), exact_pixel_side(upper, 1.0)), (i64::MIN, upper as i64));
    }

    #[test]
    fn theme_fonts_style_source_design_native_and_face_names() {
        assert_eq!(theme_font_style(None, None, None, THEME_FONT_STYLES), (13.0, "regular"));
        assert_eq!(theme_font_style(Some("title2"), None, None, THEME_FONT_STYLES), (17.0, "semibold"));
        assert_eq!(theme_font_style(Some("title2"), Some(9.0), None, THEME_FONT_STYLES), (9.0, "semibold"));
        assert_eq!(theme_font_style(Some("title2"), None, Some("light"), THEME_FONT_STYLES), (17.0, "light"));
        assert_eq!(theme_font_style(None, Some(15.0), Some("bold"), THEME_FONT_STYLES), (15.0, "bold"));
        assert_eq!(theme_font_style(Some("poster"), None, None, &[("body", 14.0, "medium")]), (14.0, "medium"));
        assert_eq!(theme_font_style(Some("poster"), None, None, &[]), (13.0, "regular"));
        assert_eq!(theme_font_style(None, Some(0.0), None, THEME_FONT_STYLES), (1.0, "regular"));
        assert_eq!(theme_font_style(None, Some(f64::NEG_INFINITY), None, THEME_FONT_STYLES), (1.0, "regular"));
        assert_eq!(theme_font_style(None, Some(200.5), None, THEME_FONT_STYLES), (200.0, "regular"));
        assert_eq!(theme_font_style(None, None, None, &[("body", 900.0, "regular")]), (200.0, "regular"));
        assert_eq!(theme_font_source(true, true, Some("app")), 0);
        assert_eq!(theme_font_source(false, true, Some("app")), 1);
        assert_eq!(theme_font_source(false, false, Some("app")), 2);
        assert_eq!(theme_font_source(false, false, Some("serif")), 3);
        assert_eq!(theme_font_source(false, false, None), 3);
        assert_eq!(dispatch(&[Input::Text("themeFonts"), Input::Text("design"), Input::Null]), Some(vec![0]));
        assert_eq!(dispatch(&[Input::Text("themeFonts"), Input::Text("design"), Input::Text("app")]), Some(vec![0]));
        let serif = dispatch(&[Input::Text("themeFonts"), Input::Text("design"), Input::Text("serif")]).unwrap();
        assert_eq!((serif[0], &serif[5..]), (1, b"serif".as_slice()));
        let fonts = [("body", 13.0), ("body.semibold", 14.0), ("caption", 11.0)];
        assert_eq!(theme_font_native(Some("body"), false, false, None, 0, None, None, &fonts), Some("body"));
        assert_eq!(theme_font_native(Some("body"), false, false, None, 0, None, Some(13.0), &fonts), Some("body"));
        assert_eq!(theme_font_native(Some("body"), false, false, None, 0, None, Some(15.0), &fonts), None);
        assert_eq!(theme_font_native(Some("body"), false, false, None, 0, Some("semibold"), None, &fonts), Some("body.semibold"));
        assert_eq!(theme_font_native(Some("body"), false, false, None, 0, Some("semibold"), Some(13.0), &fonts), Some("body"));
        assert_eq!(theme_font_native(Some("caption"), false, false, None, 0, Some("semibold"), None, &fonts), Some("caption"));
        assert_eq!(theme_font_native(Some("title"), false, false, None, 0, None, None, &fonts), None);
        assert_eq!(theme_font_native(None, false, false, None, 0, Some("semibold"), None, &fonts), None);
        assert_eq!(theme_font_native(Some("body"), true, false, None, 0, None, None, &fonts), None);
        assert_eq!(theme_font_native(Some("body"), false, true, None, 0, None, None, &fonts), None);
        assert_eq!(theme_font_native(Some("body"), false, false, Some("rounded"), 0, None, None, &fonts), None);
        assert_eq!(theme_font_native(Some("body"), false, false, None, 1, None, None, &fonts), None);
        assert_eq!(theme_font_face_name("Courier", &[(true, ""), (false, "Bold")], false), "Courier");
        assert_eq!(theme_font_face_name("Courier", &[(true, ""), (true, "Bold")], false), "Courier-Bold");
        assert_eq!(theme_font_face_name("Courier", &[(true, ""), (false, "Bold")], true), "Courier-Italic");
        assert_eq!(theme_font_face_name("Courier", &[(true, ""), (true, "Bold")], true), "Courier-BoldItalic");
        assert_eq!(theme_font_face_name("Avenir", &[(false, "Bold")], false), "Avenir-Regular");
        assert_eq!(theme_font_face_name("Avenir", &[(false, "Bold")], true), "Avenir-Italic");
    }

    #[test]
    fn chrome_bar_buttons_parse_states_defaults_and_skip_duplicates() {
        let a = [("id", Input::Text("search")), ("image", Input::Text("icon.chatSearch")), ("label", Input::Text("VoiceOver.Common.Search"))];
        let b = [("id", Input::Text("edit")), ("title", Input::Text("Navigation.Edit")), ("enabled", Input::Bool(false))];
        let c = [("id", Input::Text("more")), ("image", Input::Text("icon.chatActions")), ("hidden", Input::Bool(true)), ("menu", Input::Bool(true))];
        let items = [Input::Record(&a), Input::Record(&b), Input::Record(&c)];
        assert_eq!(
            parse_bar_buttons(Input::List(&items)),
            vec![
                ("search".into(), false, "icon.chatSearch", Some("VoiceOver.Common.Search"), false, true, false),
                ("edit".into(), true, "Navigation.Edit", None, false, false, false),
                ("more".into(), false, "icon.chatActions", None, true, true, true),
            ]
        );
        let d0 = [("image", Input::Text("icon.a"))];
        let d2 = [("id", Input::Text("x"))];
        let d3 = [("id", Input::Text("0")), ("title", Input::Text("dup"))];
        let d4 = [("title", Input::Text("Navigation.Done"))];
        let messy = [Input::Record(&d0), Input::Text("junk"), Input::Record(&d2), Input::Record(&d3), Input::Record(&d4)];
        let ids: Vec<String> = parse_bar_buttons(Input::List(&messy)).into_iter().map(|x| x.0).collect();
        assert_eq!(ids, vec!["0".to_owned(), "4".to_owned()]);
        assert!(parse_bar_buttons(Input::Null).is_empty());
        assert!(parse_bar_buttons(Input::Record(&d0)).is_empty());
    }

    #[test]
    fn chrome_sections_parse_clamp_ids_and_reselect() {
        let t2 = [Input::Text("Stats.Statistics"), Input::Text("Stats.Boosts")];
        let rec = [("titles", Input::List(&t2)), ("selected", Input::Int(1)), ("label", Input::Text("VoiceOver.Stats.Sections"))];
        assert_eq!(parse_sections(Input::Record(&rec)), Some((vec!["Stats.Statistics", "Stats.Boosts"], 1, Some("VoiceOver.Stats.Sections"), None)));
        let t1 = [Input::Text("A")];
        let hi = [("titles", Input::List(&t1)), ("selected", Input::Int(5))];
        assert_eq!(parse_sections(Input::Record(&hi)).unwrap().1, 0);
        let tab = [Input::Text("A"), Input::Text("B")];
        let dbl = [("titles", Input::List(&tab)), ("selected", Input::Double(1.0))];
        assert_eq!(parse_sections(Input::Record(&dbl)).unwrap().1, 1);
        let neg = [("titles", Input::List(&tab)), ("selected", Input::Int(-3))];
        assert_eq!(parse_sections(Input::Record(&neg)).unwrap().1, 0);
        let empty_rec = [("titles", Input::List(&[]))];
        assert_eq!(parse_sections(Input::Record(&empty_rec)), None);
        assert_eq!(parse_sections(Input::List(&t1)), None);
        let id2 = [Input::Text("media"), Input::Text("files")];
        let with_ids = [("titles", Input::List(&tab)), ("ids", Input::List(&id2)), ("selected", Input::Int(1))];
        assert_eq!(parse_sections(Input::Record(&with_ids)).unwrap().3, Some(vec!["media".into(), "files".into()]));
        let id1 = [Input::Text("media")];
        let short_ids = [("titles", Input::List(&tab)), ("ids", Input::List(&id1))];
        assert_eq!(parse_sections(Input::Record(&short_ids)).unwrap().3, None);
        let no_ids = [("titles", Input::List(&t1))];
        assert_eq!(parse_sections(Input::Record(&no_ids)).unwrap().3, None);
        let old = ["members", "media", "files", "links", "voice"];
        assert_eq!(reselect_section(&old, 2, &["stories", "members", "media", "files", "links", "voice"]), 3);
        assert_eq!(reselect_section(&old, 2, &["members", "media", "links", "voice"]), 1);
        assert_eq!(reselect_section(&old, 2, &["links", "voice"]), 1);
        assert_eq!(reselect_section(&old, 0, &["links", "voice"]), 1);
        assert_eq!(reselect_section(&old, 4, &["voice"]), 0);
        assert_eq!(reselect_section(&old, 9, &["a", "b"]), 1);
        assert_eq!(reselect_section(&old, 1, &[]), 0);
    }

    #[test]
    fn system_locale_parses_posix_and_windows_identifiers() {
        assert_eq!(parse_posix_locale("LC_TIME", &[("LANG", "ru_RU.UTF-8")]).unwrap().1, "ru-RU");
        assert_eq!(parse_posix_locale("LC_NUMERIC", &[("LANG", "ru_RU.UTF-8")]).unwrap().1, "ru-RU");
        let mixed = [("LANG", "en_US.UTF-8"), ("LC_TIME", "de_DE.UTF-8"), ("LC_NUMERIC", "fr_FR.UTF-8"), ("LC_MESSAGES", "it_IT"), ("LANGUAGE", "pl")];
        assert_eq!(parse_posix_locale("LC_TIME", &mixed).unwrap().1, "de-DE");
        assert_eq!(parse_posix_locale("LC_NUMERIC", &mixed).unwrap().1, "fr-FR");
        let all = [("LANG", "en_US.UTF-8"), ("LC_TIME", "de_DE.UTF-8"), ("LC_NUMERIC", "fr_FR.UTF-8"), ("LC_ALL", "ja_JP.UTF-8")];
        assert_eq!(parse_posix_locale("LC_TIME", &all).unwrap().1, "ja-JP");
        assert_eq!(parse_posix_locale("LC_NUMERIC", &all).unwrap().1, "ja-JP");
        assert_eq!(parse_posix_locale("LC_TIME", &[("LC_ALL", ""), ("LC_TIME", ""), ("LANG", "tr_TR")]).unwrap().1, "tr-TR");
        assert_eq!(parse_posix_locale("LC_TIME", &[]), None);
        assert_eq!(parse_posix_locale("LC_TIME", &[("LANGUAGE", "de"), ("LC_MESSAGES", "de_DE")]), None);
        for (name, expected) in [
            ("de_DE.UTF-8@euro", "de-DE"), ("de_DE@euro", "de-DE"), ("sr_RS@latin", "sr-Latn-RS"), ("sr_RS.UTF-8@latin", "sr-Latn-RS"),
            ("uz_UZ@cyrillic", "uz-Cyrl-UZ"), ("tt_RU@iqtelif", "tt-Latn-RU"), ("ks_IN.UTF-8@devanagari", "ks-Deva-IN"),
            ("ca_ES@valencia", "ca-ES"), ("de", "de"), ("es_419", "es-419"), ("nds_DE", "nds-DE"), ("en_DK.utf8", "en-DK"),
        ] {
            assert_eq!(parse_posix_locale("LC_TIME", &[("LANG", name)]).unwrap().1, expected, "{name}");
        }
        for bad in ["../../etc", "d e", "_DE", "de_", "de__DE", "/usr/lib/locale/de", ".UTF-8", "@latin", "дe_DE", "de_ДЕ", "de_D/E"] {
            assert_eq!(parse_posix_locale("LC_TIME", &[("LC_ALL", bad), ("LANG", "ru_RU.UTF-8")]), None, "{bad}");
        }
        for (name, expected) in [
            ("ru-RU", "ru-RU"), ("sr-Latn-RS", "sr-Latn-RS"), ("es-ES_tradnl", "es-ES"),
            ("de-DE_phoneb", "de-DE"), ("en", "en"), ("en-US-u-hc-h23", "en-US-u-hc-h23"),
        ] {
            assert_eq!(parse_windows_locale(name).unwrap().1, expected, "{name}");
        }
        for bad in ["", "ru--RU"] {
            assert_eq!(parse_windows_locale(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_rectangle_without_a_size_lies_inside_or_outside_like_a_point() {
        let bounds = [0.0, 0.0, 100.0, 80.0];
        for (rect, inside) in [
            ([10.0, 10.0, 0.0, 20.0], true),
            ([0.0, 10.0, 0.0, 20.0], true),
            ([10.0, 0.0, 20.0, 0.0], true),
            ([100.0, 10.0, 0.0, 20.0], false),
            ([10.0, 80.0, 10.0, 0.0], false),
            ([130.0, 10.0, 0.0, 20.0], false),
            ([100.0, 10.0, 5.0, 20.0], false),
            ([-5.0, 10.0, 5.0, 20.0], false),
            ([-5.0, 10.0, 6.0, 20.0], true),
        ] {
            assert_eq!(rect_intersects(bounds, rect), inside, "{rect:?}");
            assert_eq!(rect_intersects(rect, bounds), inside, "{rect:?}");
        }
    }

    #[test]
    fn element_inspection_builds_clips_containers_colors_measurements_and_why() {
        let bounds = [Input::Double(0.0), Input::Double(0.0), Input::Double(100.0), Input::Double(80.0)];
        let layout = [Input::Double(50.0), Input::Null, Input::Double(12.0), Input::Null, Input::Double(0.0), Input::Double(0.0), Input::Double(0.0), Input::Double(0.0), Input::Double(0.0), Input::Null, Input::Null, Input::Null];
        let empty_style = [Input::List(&[]), Input::Double(0.0), Input::Double(1.0), Input::Double(0.0)];
        let anc_box = [
            Input::Text("box"), Input::Text("vstack"), Input::Bool(false), Input::Bool(false), Input::Bool(true),
            Input::Double(0.0), Input::Double(0.0), Input::Double(40.0), Input::Double(25.0),
            Input::Double(40.0), Input::Double(25.0), Input::Null, Input::Null,
            Input::Double(0.0), Input::Double(0.0), Input::Double(0.0), Input::Double(0.0),
            Input::Null, Input::Null, Input::Null, Input::Null,
        ];
        let anc_feed = [
            Input::Text("feed"), Input::Text("scrollView"), Input::Bool(false), Input::Bool(false), Input::Bool(true),
            Input::Double(0.0), Input::Double(0.0), Input::Double(100.0), Input::Double(80.0),
            Input::Double(100.0), Input::Double(80.0), Input::Null, Input::Null,
            Input::Double(0.0), Input::Double(0.0), Input::Double(0.0), Input::Double(0.0),
            Input::Null, Input::Null, Input::Null, Input::Null,
        ];
        let ancs = [Input::List(&anc_box), Input::List(&anc_feed)];
        let partial = [Input::Double(30.0), Input::Double(5.0), Input::Double(20.0), Input::Double(10.0)];
        let clip_json = inspect_element_json(&[Input::Text("clip?"), Input::List(&bounds), Input::List(&partial), Input::Bool(false), Input::List(&layout), Input::List(&empty_style), Input::List(&[]), Input::List(&ancs)]).unwrap();
        assert!(clip_json.contains(r#""clippedBy":["box"]"#));
        assert!(clip_json.contains(r#""visible":true"#));
        assert!(!clip_json.contains(r#""offscreen""#));
        assert!(clip_json.contains(r#""why":"Clipped by box""#));
        let out_box = [Input::Double(50.0), Input::Double(5.0), Input::Double(20.0), Input::Double(10.0)];
        let out_box_json = inspect_element_json(&[Input::Null, Input::List(&bounds), Input::List(&out_box), Input::Bool(false), Input::List(&layout), Input::List(&empty_style), Input::List(&[]), Input::List(&ancs)]).unwrap();
        assert!(out_box_json.contains(r#""visible":false"#) && !out_box_json.contains(r#""offscreen""#));
        let out_vp = [Input::Double(130.0), Input::Double(5.0), Input::Double(20.0), Input::Double(10.0)];
        let out_vp_json = inspect_element_json(&[Input::Null, Input::List(&bounds), Input::List(&out_vp), Input::Bool(false), Input::List(&layout), Input::List(&empty_style), Input::List(&[]), Input::List(&ancs)]).unwrap();
        assert!(out_vp_json.contains(r#""clippedBy":["viewport","box","feed"]"#) && out_vp_json.contains(r#""offscreen":true"#));
        let rgb = [Input::Double(0.0), Input::Double(0.5), Input::Double(1.0), Input::Double(1.0)];
        let fg = [Input::Text("foreground"), Input::List(&rgb), Input::Text("token(\"text\")")];
        let inks = [Input::List(&fg)];
        let color_style = [Input::List(&inks), Input::Double(0.0), Input::Double(1.0), Input::Double(0.0)];
        let color_json = inspect_element_json(&[Input::Text("Which COLOUR?"), Input::List(&bounds), Input::List(&partial), Input::Bool(false), Input::List(&layout), Input::List(&color_style), Input::List(&[]), Input::List(&ancs)]).unwrap();
        assert!(color_json.contains(r##""foreground":"#0080FFFF""##));
        assert!(color_json.contains(r#""why":"foreground from token(\"text\")""#));
        assert!(!color_json.contains(r#""layout""#));
        let size_json = inspect_element_json(&[Input::Text("What size?"), Input::List(&bounds), Input::List(&partial), Input::Bool(false), Input::List(&layout), Input::List(&empty_style), Input::List(&[]), Input::List(&ancs)]).unwrap();
        assert!(size_json.contains(r#""why":"fixed 50.0 × fixed 12.0 in box""#));
        let text_ok = [Input::Text("Test 12.0"), Input::Text("default"), Input::Double(42.0), Input::Int(1), Input::Double(42.5), Input::Int(1)];
        let ok_json = inspect_element_json(&[Input::Text("truncated?"), Input::List(&bounds), Input::List(&partial), Input::Bool(false), Input::List(&layout), Input::List(&empty_style), Input::List(&text_ok), Input::List(&[])]).unwrap();
        assert!(ok_json.contains(r#""truncated":false"#));
        let text_over = [Input::Text("Test 12.0"), Input::Text("default"), Input::Double(42.0), Input::Int(1), Input::Double(42.6), Input::Int(1)];
        let over_json = inspect_element_json(&[Input::Text("truncated?"), Input::List(&bounds), Input::List(&partial), Input::Bool(false), Input::List(&layout), Input::List(&empty_style), Input::List(&text_over), Input::List(&[])]).unwrap();
        assert!(over_json.contains(r#""why":"Text exceeds the available width at the configured line limit.""#));
        let text_lines = [Input::Text("Test 12.0"), Input::Text("default"), Input::Double(42.0), Input::Int(1), Input::Double(2.0), Input::Int(2)];
        let lines_json = inspect_element_json(&[Input::Text("truncated?"), Input::List(&bounds), Input::List(&partial), Input::Bool(false), Input::List(&layout), Input::List(&empty_style), Input::List(&text_lines), Input::List(&[])]).unwrap();
        assert!(lines_json.contains(r#""truncated":true"#));
    }
}
