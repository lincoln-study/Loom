#![forbid(unsafe_code)]

use crate::{LoomBridgeAnswer, bytes, find, keep};
use loom_render::context::{
    bitmap::{self, BitmapContext},
    codec::{Reader, Writer},
};
use std::sync::Mutex;

pub(crate) fn render(packet: &[u8]) -> LoomBridgeAnswer {
    let mut reader = Reader::new(packet);
    match reader.u8() {
        Some(0) => bytes(|| bitmap::render_packet(&mut reader)),
        Some(1) => bytes(|| query_state(&mut reader)),
        Some(2) => bytes(|| crate::picture_layer::context::batch(&mut reader)),
        Some(3) => match crate::picture_layer::draw_packet(&mut reader) {
            Some(()) => LoomBridgeAnswer::empty(crate::DONE),
            None => crate::REFUSED_ANSWER,
        },
        Some(4) => bytes(|| crate::picture_layer::host::finish(&mut reader)),
        Some(5) => bytes(|| placement_op(&mut reader)),
        Some(6) => bytes(|| raster_plan_op(&mut reader)),
        Some(7) => bytes(|| symbol_style_op(&mut reader)),
        _ => crate::REFUSED_ANSWER,
    }
}

fn placement_op(reader: &mut Reader<'_>) -> Option<Vec<u8>> {
    use loom_render::{Frame, placement::Placement, runtime::Size};
    match reader.u8()? {
        0 => {
            let mode = std::str::from_utf8(reader.bytes_vec()?).ok()?;
            let placement = Placement::parse(mode)?;
            let mut out = Writer::with_capacity(40);
            match placement {
                Placement::Fit => out.u8(0),
                Placement::Fill => out.u8(1),
                Placement::Stretch => out.u8(2),
                Placement::Center => out.u8(3),
                Placement::Slice(insets) => {
                    out.u8(if mode.starts_with("nine") { 5 } else { 4 });
                    for v in insets {
                        out.f64(v);
                    }
                }
                Placement::Viewport(f) => {
                    out.u8(6);
                    out.frame(f);
                }
            }
            Some(out.into_bytes())
        }
        1 => {
            let placement = match reader.u8()? {
                0 => Placement::Fit,
                1 => Placement::Fill,
                2 => Placement::Stretch,
                3 => Placement::Center,
                4 | 5 => Placement::Slice([0.; 4]),
                6 => Placement::Viewport(Frame::default()),
                _ => return None,
            };
            let source = Size { width: reader.f64()?, height: reader.f64()? };
            let frame = reader.frame()?;
            let mut out = Writer::with_capacity(32);
            out.frame(placement.rect(source, frame));
            Some(out.into_bytes())
        }
        2 => {
            let insets = [reader.f64()?, reader.f64()?, reader.f64()?, reader.f64()?];
            let source = Size { width: reader.f64()?, height: reader.f64()? };
            let frame = reader.frame()?;
            let has_snap = reader.bool()?;
            let (near, far) = if has_snap {
                ((reader.f64()?, reader.f64()?), (reader.f64()?, reader.f64()?))
            } else {
                ((0., 0.), (0., 0.))
            };
            let mut step = 0;
            let parts = Placement::Slice(insets).slice_parts(source, frame, |x, y| {
                step += 1;
                if !has_snap { (x, y) } else if step == 1 { near } else { far }
            });
            let mut out = Writer::with_capacity(4 + parts.len() * 64);
            out.u32(parts.len() as u32);
            for (target, picture) in parts {
                out.frame(target);
                out.frame(picture);
            }
            Some(out.into_bytes())
        }
        _ => None,
    }
}

fn raster_plan_op(reader: &mut Reader<'_>) -> Option<Vec<u8>> {
    use loom_render::{placement::{raster_cut, raster_plan}, runtime::Size};
    match reader.u8()? {
        0 => {
            let rect = reader.frame()?;
            let scale = reader.f64()?;
            let (w, h) = raster_plan(rect, scale)?;
            let mut out = Writer::with_capacity(8);
            out.u32(w as u32);
            out.u32(h as u32);
            Some(out.into_bytes())
        }
        1 => {
            let rect = reader.frame()?;
            let canvas = Size { width: reader.f64()?, height: reader.f64()? };
            let scale = reader.f64()?;
            let [x, y, w, h] = raster_cut(rect, canvas, scale)?;
            let mut out = Writer::with_capacity(16);
            for v in [x, y, w, h] {
                out.u32(v as u32);
            }
            Some(out.into_bytes())
        }
        _ => None,
    }
}

fn symbol_style_op(reader: &mut Reader<'_>) -> Option<Vec<u8>> {
    use loom_render::{placement::{symbol_clamp_size, symbol_draw_rect, symbol_natural_size, symbol_raster_size}, runtime::Size};
    match reader.u8()? {
        0 => {
            let mut out = Writer::with_capacity(8);
            out.f64(symbol_clamp_size(reader.f64()?));
            Some(out.into_bytes())
        }
        1 => {
            let natural = Size { width: reader.f64()?, height: reader.f64()? };
            let mode = std::str::from_utf8(reader.bytes_vec()?).ok()?;
            let has_slice = reader.bool()?;
            let scale = reader.f64()?;
            let size = symbol_raster_size(natural, mode, has_slice, scale)?;
            let mut out = Writer::with_capacity(16);
            out.f64(size.width);
            out.f64(size.height);
            Some(out.into_bytes())
        }
        2 => {
            let size = reader.f64()?;
            let art = Size { width: reader.f64()?, height: reader.f64()? };
            let natural = symbol_natural_size(size, art)?;
            let mut out = Writer::with_capacity(16);
            out.f64(natural.width);
            out.f64(natural.height);
            Some(out.into_bytes())
        }
        3 => {
            let natural = Size { width: reader.f64()?, height: reader.f64()? };
            let in_size = Size { width: reader.f64()?, height: reader.f64()? };
            let shrink_only = reader.bool()?;
            let mut out = Writer::with_capacity(32);
            out.frame(symbol_draw_rect(natural, in_size, shrink_only));
            Some(out.into_bytes())
        }
        _ => None,
    }
}

fn query_state(reader: &mut Reader<'_>) -> Option<Vec<u8>> {
    let requested_id = reader.u64()?;
    let width = reader.u32()? as usize;
    let height = reader.u32()? as usize;
    let (handle_id, handle) = if requested_id == 0 {
        let ctx = BitmapContext::new(width, height, true, false)?;
        let answer = keep(|_: &Mutex<BitmapContext>| 0, || Some(Mutex::new(ctx)));
        if answer.state != crate::DONE || answer.id == 0 {
            return None;
        }
        (answer.id, find::<Mutex<BitmapContext>>(answer.id)?)
    } else {
        (requested_id, find::<Mutex<BitmapContext>>(requested_id)?)
    };
    let mut guard = handle.lock().ok()?;
    if bitmap::apply_ops(&mut guard, reader, &[]).is_none() {
        drop(guard);
        if requested_id == 0 {
            crate::free(handle_id);
        }
        return None;
    }
    let mut out = Writer::with_capacity(144);
    out.u64(handle_id);
    bitmap::write_query_state(&guard, &mut out);
    Some(out.into_bytes())
}
