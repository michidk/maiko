use super::*;

pub(super) fn assess_jump(samples: &[Value]) -> Result<Value> {
    let initial = samples
        .first()
        .context("Jump needs an initial grounded sample")?;
    let y = |sample: &Value| sample["position"][1].as_i64().unwrap();
    let supported = |sample: &Value| {
        sample["motion"][1] == 0 && sample["motion"][2] == 0 && sample["jump_key"] == 0
    };
    ensure!(
        supported(initial),
        "Jump started while airborne or key held"
    );
    ensure!(
        samples
            .iter()
            .all(|sample| sample["actor"] == initial["actor"] && sample["position"][1].is_i64()),
        "Selected actor changed during jump observation"
    );
    let baseline = y(initial);
    let apex = (0..samples.len()).min_by_key(|i| y(&samples[*i])).unwrap();
    let highest = y(&samples[apex]);
    let ascent = highest < baseline - 512;
    let descent = samples[apex + 1..]
        .iter()
        .any(|sample| y(sample) > highest + 512);
    let grounded = |sample: &Value| (y(sample) - baseline).abs() <= 512 && supported(sample);
    let landing = (apex + 1..samples.len()).find(|i| grounded(&samples[*i]));
    // Crossing the starting height alone does not demonstrate a landing.
    let landed = ascent
        && descent
        && landing.is_some_and(|i| samples.len() - i >= 3 && samples[i..].iter().all(grounded));
    Ok(json!({"ascent":ascent,"descent":descent,"landed":landed,
        "queued_observed":samples.iter().any(|s|s["motion"][2]!=0),
        "falling_observed":samples.iter().any(|s|s["motion"][1]!=0),
        "baseline_y":baseline,"apex_y":highest,"final_y":y(samples.last().unwrap()),
        "apex_index":apex,"landing_index":landing}))
}

// Original fixed clock runs at 12 Hz. Allow presentation jitter because
// STATE is logged after rendering. Only count complete 11-to-0 sequences.
#[cfg(test)]
fn fixed_clock_countdowns(text: &str) -> Vec<Value> {
    let mut active = std::collections::HashMap::new();
    let mut completed = vec![];
    let pattern =
        regex::Regex::new(r"STATE ms=(\d+) frame=(\d+) ui=(\d+) actor=([0-9a-f]+) startup=(\d+)")
            .unwrap();
    for captures in pattern.captures_iter(text) {
        let (_, [ms, frame, ui, actor, remaining]) = captures.extract();
        if ui != "31" || actor == "00000000" {
            continue;
        }
        let (ms, frame, remaining) = (
            ms.parse::<u32>().unwrap(),
            frame.parse::<i64>().unwrap(),
            remaining.parse::<u32>().unwrap(),
        );
        if remaining == 11 {
            active.insert(actor, (ms, frame, remaining));
        } else if let Some((start, first, previous)) = active.get_mut(actor) {
            if remaining == *previous {
                continue;
            }
            if remaining + 1 != *previous {
                active.remove(actor);
                continue;
            }
            *previous = remaining;
            if remaining == 0 {
                let elapsed = ms.wrapping_sub(*start);
                completed.push(json!({"actor":actor,"intervals":11,"elapsed_ms":elapsed,"rendered_frames":frame-*first,"paced":elapsed>=850}));
                active.remove(actor);
            }
        }
    }
    completed
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(y: i32, queued: u8, falling: u8, held: u8) -> Value {
        json!({"actor":"0x20000000","position":[0,y,0],"motion":[0,falling,queued],"jump_key":held})
    }
    fn ground() -> Value {
        sample(0, 0, 0, 0)
    }
    #[test]
    fn supported_landing() {
        let result = assess_jump(&[
            ground(),
            sample(-1024, 1, 0, 1),
            sample(-2048, 0, 1, 0),
            sample(-1024, 0, 1, 0),
            ground(),
            ground(),
            ground(),
        ])
        .unwrap();
        for flag in [
            "ascent",
            "descent",
            "landed",
            "queued_observed",
            "falling_observed",
        ] {
            assert_eq!(result[flag], true);
        }
    }
    #[test]
    fn endless_rise_and_frozen_airborne() {
        for trace in [
            [ground(), sample(-1024, 1, 0, 0), sample(-2048, 1, 0, 0)],
            [ground(), sample(-1024, 0, 1, 0), sample(-1024, 0, 1, 0)],
        ] {
            let result = assess_jump(&trace).unwrap();
            assert_eq!(result["ascent"], true);
            assert_eq!(result["descent"], false);
            assert_eq!(result["landed"], false);
        }
    }
    #[test]
    fn crossing_or_held_does_not_prove_landing() {
        for end in [
            vec![sample(0, 0, 1, 0); 3],
            vec![sample(0, 0, 0, 1); 3],
            vec![ground(), sample(-1024, 1, 0, 0), sample(-2048, 1, 0, 0)],
        ] {
            let mut trace = vec![ground(), sample(-2048, 0, 1, 0)];
            trace.extend(end);
            assert_eq!(assess_jump(&trace).unwrap()["landed"], false);
        }
    }
    #[test]
    fn actor_changed_or_airborne_start() {
        assert!(assess_jump(&[sample(0, 0, 1, 0)]).is_err());
        assert!(assess_jump(&[sample(0, 0, 0, 1)]).is_err());
        let mut changed = ground();
        changed["actor"] = json!("0x30000000");
        assert!(assess_jump(&[ground(), changed]).is_err());
    }
    #[test]
    fn no_jump() {
        let result = assess_jump(&vec![ground(); 10]).unwrap();
        for flag in ["ascent", "descent", "landed"] {
            assert_eq!(result[flag], false);
        }
    }
    fn countdown(step: u32) -> String {
        (0..12)
            .map(|i| {
                format!(
                    "STATE ms={} frame={} ui=31 actor=12345678 startup={}\n",
                    i * step,
                    i + 1,
                    11 - i
                )
            })
            .collect()
    }
    #[test]
    fn fast_steps_fail() {
        let result = fixed_clock_countdowns(&countdown(33));
        assert_eq!(result[0]["elapsed_ms"], 363);
        assert_eq!(result[0]["paced"], false);
    }
    #[test]
    fn wall_time_passes() {
        let result = fixed_clock_countdowns(&countdown(84));
        assert_eq!(result[0]["intervals"], 11);
        assert_eq!(result[0]["paced"], true);
    }
    #[test]
    fn reset_and_incomplete() {
        let prefix = countdown(33).replace("startup=8", "startup=12");
        assert!(fixed_clock_countdowns(&prefix).is_empty());
        let result = fixed_clock_countdowns(&(prefix + &countdown(84)));
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["paced"], true);
    }
    #[test]
    fn menu_and_unselected() {
        assert!(fixed_clock_countdowns(&countdown(84).replace("ui=31", "ui=30")).is_empty());
        assert!(fixed_clock_countdowns(&countdown(84).replace("12345678", "00000000")).is_empty());
    }
}
