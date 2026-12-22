#[cfg(test)]
mod trace {
    use super::*;

    #[test]
    fn the_shadow_agrees_with_the_editor() {
        let trace = std::fs::read_to_string(std::env::var("TRACE_OUT").unwrap()).unwrap();
        let mut shared = ImeShared::default();
        let (mut steps, mut wrong, mut history) = (0, 0, Vec::new());
        for line in trace.lines() {
            let part: Vec<&str> = line.split('\t').collect();
            let number = |i: usize| part[i].parse::<i32>().unwrap();
            let clamp = |shared: &ImeShared, value: i32| (value.max(0) as usize).min(utf16_len(&shared.text));
            match part[0] {
                "N" => {
                    let caret = utf16_len(part[3]);
                    shared = ImeShared {
                        limit: number(1) as usize,
                        flags: number(2) as u32,
                        text: part[3].to_owned(),
                        sel_start: caret,
                        sel_end: caret,
                        ..Default::default()
                    };
                    history.clear();
                }
                "C" | "K" => {
                    let (s, e) = composing_range(&shared).unwrap_or_else(|| selected_range(&shared));
                    replace_range_shadow(&mut shared, s, e, part[2], number(1), part[0] == "C");
                }
                "F" => {
                    finish_composing(&mut shared);
                }
                "R" => {
                    let (a, b) = (clamp(&shared, number(1)), clamp(&shared, number(2)));
                    if a == b {
                        finish_composing(&mut shared);
                    } else {
                        let (_, s) = snap_cluster_byte(&shared.text, a.min(b), false);
                        let (_, e) = snap_cluster_byte(&shared.text, a.max(b), true);
                        move_composing(&mut shared, s, e.max(s));
                    }
                }
                "S" => {
                    let (a, b) = (clamp(&shared, number(1)), clamp(&shared, number(2)));
                    let (_, s) = snap_cluster_byte(&shared.text, a.min(b), false);
                    let (_, e) = snap_cluster_byte(&shared.text, a.max(b), a != b);
                    shared.sel_start = s;
                    shared.sel_end = e.max(s);
                }
                "P" => {
                    let (a, b) = (clamp(&shared, number(1)), clamp(&shared, number(2)));
                    replace_text_shadow(&mut shared, a, b, part[4], number(3));
                }
                "E" => {
                    finish_composing(&mut shared);
                    let (s, e) = selected_range(&shared);
                    replace_range_shadow(&mut shared, s, e, "\n", 1, false);
                }
                _ => {
                    steps += 1;
                    let (s, e) = selected_range(&shared);
                    let (cs, ce) = composing_range(&shared).map_or((-1, -1), |(a, b)| (a as i32, b as i32));
                    let ours = format!("=\t{s}\t{e}\t{cs}\t{ce}\t{}", shared.text.replace('\n', "\\n"));
                    if ours != line {
                        wrong += 1;
                        if wrong <= 12 {
                            println!("MISMATCH after:\n{}\n editor {line}\n shadow {ours}\n", history.join("\n"));
                        }
                        shared.text = part[5].replace("\\n", "\n");
                        shared.sel_start = number(1) as usize;
                        shared.sel_end = number(2) as usize;
                        shared.comp_start = number(3);
                        shared.comp_end = number(4);
                    }
                }
            }
            history.push(line.to_owned());
        }
        println!("steps {steps} mismatches {wrong}");
        assert_eq!(wrong, 0);
    }
}
