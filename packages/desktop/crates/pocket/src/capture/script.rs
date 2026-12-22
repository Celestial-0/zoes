//! The lines `--capture` runs, whether from a script file (`.ui-review/scenarios/<name>.txt`), a `<name>=<step>,…`
//! spec, or a `--serve` socket. One per line; `#` starts a comment.
//!
//! - `<step>`: a named capture step.
//! - `key <combo>`, `type <text>`.
//! - `click|right-click|hand-click|jiggle-click|move <at>`, where `<at>` is `<x> <y>` in window points or one or more
//!   `#<id>` words: the center of the topmost element with the last id, inside elements with the ones before it in
//!   order (`#row`, `#sidebar #row`). `*` in an id matches any text (`#aside-tree:*/fix-ota-resume`). A shot's layout
//!   file lists each element's id path.
//! - `drag|drop <at> <file>`, `paste-image <png>`, `import-theme <file>`, `background <picture>`.
//! - `pan|hand-pan|hand-hold|slow-pan <at> <dx> <dy>`, `scroll|bench-scroll <at> <dx> <dy>`, `pinch <at> <delta>`.
//! - `wait <ms>`, `reset`, `shot <name>` (`impl-<name>.png` and `impl-<name>.layout.json`), `quit`.
//! - `fixture <scenario>` and `env VAR=value …` are for capture.sh and drive.sh, which start the fixture; the app skips them.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    At(f32, f32),
    /// Id patterns, outermost first.
    Id(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Click,
    Right,
    /// A frame is drawn while the button is down.
    Hand,
    /// The pointer shifts 2pt while the button is down.
    Jiggle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pan {
    Drag,
    /// A frame is drawn after the press and each move.
    Hand,
    /// As `Hand`, stopping before the release.
    Hold,
    /// The pointer carried over a second of the app's own frames, held half a second, then let go.
    Slow,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Step(String),
    Key(String),
    Type(String),
    Press(Press, Target),
    Move(Target),
    /// A Finder drag over `at`, dropped there when `drop` is set.
    File {
        at: Target,
        file: PathBuf,
        drop: bool,
    },
    PasteImage(PathBuf),
    ImportTheme(PathBuf),
    Background(PathBuf),
    Pan(Pan, Target, (f32, f32)),
    Scroll {
        at: Target,
        by: (f32, f32),
        bench: bool,
    },
    Pinch(Target, f32),
    Wait(u64),
    Reset,
    Shot(String),
    Quit,
}

/// Parses one line, `Ok(None)` for one the app skips. `known` says whether a step of that name exists; a bare word
/// that names one is that step, so the no-op `wait` step stays one.
pub fn parse(line: &str, known: impl Fn(&str) -> bool) -> Result<Option<Action>, String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return Ok(None);
    }
    let (word, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(w, r)| (w, r.trim()));
    if rest.is_empty() && known(word) {
        return Ok(Some(Action::Step(word.into())));
    }
    let fail = |usage: &str| format!("`{line}`: expected `{word} {usage}`");
    let command = match word {
        "fixture" | "env" => return Ok(None),
        "key" if !rest.is_empty() => Action::Key(rest.into()),
        "key" => return Err(fail("<combo>")),
        "type" if !rest.is_empty() => Action::Type(rest.into()),
        "type" => return Err(fail("<text>")),
        "click" | "right-click" | "hand-click" | "jiggle-click" | "move" => {
            let (at, extra) = target(rest).ok_or_else(|| fail("<x> <y> | #<id>"))?;
            if !extra.is_empty() {
                return Err(fail("<x> <y> | #<id>"));
            }
            match word {
                "move" => Action::Move(at),
                "right-click" => Action::Press(Press::Right, at),
                "hand-click" => Action::Press(Press::Hand, at),
                "jiggle-click" => Action::Press(Press::Jiggle, at),
                _ => Action::Press(Press::Click, at),
            }
        }
        "drag" | "drop" => {
            let (at, file) = target(rest).filter(|(_, f)| !f.is_empty()).ok_or_else(|| fail("<x> <y> | #<id> <file>"))?;
            Action::File { at, file: file.into(), drop: word == "drop" }
        }
        "paste-image" | "import-theme" | "background" if !rest.is_empty() => match word {
            "paste-image" => Action::PasteImage(rest.into()),
            "import-theme" => Action::ImportTheme(rest.into()),
            _ => Action::Background(rest.into()),
        },
        "paste-image" | "import-theme" | "background" => return Err(fail("<file>")),
        "pan" | "hand-pan" | "hand-hold" | "slow-pan" | "scroll" | "bench-scroll" => {
            let (at, by) = target(rest).and_then(|(at, by)| Some((at, pair(by)?))).ok_or_else(|| fail("<x> <y> | #<id> <dx> <dy>"))?;
            match word {
                "pan" => Action::Pan(Pan::Drag, at, by),
                "hand-pan" => Action::Pan(Pan::Hand, at, by),
                "hand-hold" => Action::Pan(Pan::Hold, at, by),
                "slow-pan" => Action::Pan(Pan::Slow, at, by),
                _ => Action::Scroll { at, by, bench: word == "bench-scroll" },
            }
        }
        "pinch" => {
            let (at, delta) = target(rest).and_then(|(at, d)| Some((at, d.parse().ok()?))).ok_or_else(|| fail("<x> <y> | #<id> <delta>"))?;
            Action::Pinch(at, delta)
        }
        "wait" => Action::Wait(rest.parse().map_err(|_| fail("<ms>"))?),
        "shot" if valid_name(rest) => Action::Shot(rest.into()),
        "shot" => return Err(fail("<name of letters, digits, `-`, `_` or `.`>")),
        "reset" if rest.is_empty() => Action::Reset,
        "quit" if rest.is_empty() => Action::Quit,
        _ => return Err(format!("`{line}`: no step or command `{word}`")),
    };
    Ok(Some(command))
}

/// A `<name>=<step>,<step>` spec: its steps, then a shot named `<name>`. Its steps take no arguments; a step that
/// needs one is written in a script.
pub fn parse_spec(spec: &str, known: impl Fn(&str) -> bool) -> Result<Vec<Action>, String> {
    let (name, list) = spec.split_once('=').unwrap_or((spec, ""));
    if !valid_name(name) {
        return Err(format!("`{spec}`: a screen's name is letters, digits, `-`, `_` or `.`"));
    }
    let mut commands = Vec::new();
    for step in list.split(',').filter(|s| !s.is_empty()) {
        match parse(step, &known).map_err(|e| format!("{e} in {spec}; a step with arguments goes in a script"))? {
            Some(c) => commands.push(c),
            None => return Err(format!("`{step}` in {spec} is not a step")),
        }
    }
    commands.push(Action::Shot(name.into()));
    Ok(commands)
}

pub fn parse_script(text: &str, known: impl Fn(&str) -> bool) -> Result<Vec<Action>, String> {
    text.lines().enumerate().filter_map(|(n, line)| parse(line, &known).map_err(|e| format!("line {}: {e}", n + 1)).transpose()).collect()
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// `<x> <y>` or `#<id> …` at the start of `s`, and what follows it.
fn target(s: &str) -> Option<(Target, &str)> {
    if s.starts_with('#') {
        let (mut ids, mut rest) = (Vec::new(), s);
        while let Some(id) = rest.strip_prefix('#') {
            let (id, after) = id.split_once(char::is_whitespace).map_or((id, ""), |(i, r)| (i, r.trim_start()));
            if id.is_empty() {
                return None;
            }
            ids.push(id.to_string());
            rest = after;
        }
        return Some((Target::Id(ids), rest.trim()));
    }
    let (x, rest) = s.trim_start().split_once(char::is_whitespace)?;
    let rest = rest.trim_start();
    let (y, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    Some((Target::At(x.parse().ok()?, y.parse().ok()?), rest.trim()))
}

fn pair(s: &str) -> Option<(f32, f32)> {
    let (a, b) = s.split_once(char::is_whitespace)?;
    Some((a.parse().ok()?, b.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str) -> bool {
        matches!(name, "session" | "wait" | "dark")
    }

    fn one(line: &str) -> Action {
        parse(line, known).unwrap().unwrap()
    }

    #[test]
    fn a_script_reads_steps_inputs_and_shots_in_order() {
        let script = "fixture chat\nenv FIXTURE_ONE_SIDEBAR=1\n# open it\nsession\n\nkey cmd-n\ntype Fix the parser test\nclick 792 451.5\nclick #new-session\nshot typed\n";
        assert_eq!(
            parse_script(script, known).unwrap(),
            vec![
                Action::Step("session".into()),
                Action::Key("cmd-n".into()),
                Action::Type("Fix the parser test".into()),
                Action::Press(Press::Click, Target::At(792., 451.5)),
                Action::Press(Press::Click, Target::Id(vec!["new-session".into()])),
                Action::Shot("typed".into()),
            ]
        );
    }

    #[test]
    fn inputs_take_their_arguments_inline() {
        assert_eq!(one("drop 10 20 /tmp/a file.png"), Action::File { at: Target::At(10., 20.), file: "/tmp/a file.png".into(), drop: true });
        assert_eq!(one("drag #tree #row /tmp/x"), Action::File { at: Target::Id(vec!["tree".into(), "row".into()]), file: "/tmp/x".into(), drop: false });
        assert_eq!(one("click #aside-tree:/tmp/a/b"), Action::Press(Press::Click, Target::Id(vec!["aside-tree:/tmp/a/b".into()])));
        assert_eq!(one("pan 5 6 -30 0"), Action::Pan(Pan::Drag, Target::At(5., 6.), (-30., 0.)));
        assert_eq!(one("hand-hold #handle 0 40"), Action::Pan(Pan::Hold, Target::Id(vec!["handle".into()]), (0., 40.)));
        assert_eq!(one("bench-scroll 700 400 0 -12"), Action::Scroll { at: Target::At(700., 400.), by: (0., -12.), bench: true });
        assert_eq!(one("pinch 400 300 -0.25"), Action::Pinch(Target::At(400., 300.), -0.25));
        assert_eq!(one("right-click #row"), Action::Press(Press::Right, Target::Id(vec!["row".into()])));
        assert_eq!(one("wait 1500"), Action::Wait(1500));
        assert_eq!(one("drop  10   20  /tmp/x"), Action::File { at: Target::At(10., 20.), file: "/tmp/x".into(), drop: true });
    }

    #[test]
    fn a_bare_word_naming_a_step_is_that_step() {
        assert_eq!(one("wait"), Action::Step("wait".into()));
        assert_eq!(one("reset"), Action::Reset);
    }

    #[test]
    fn a_line_missing_its_arguments_is_rejected() {
        for line in [
            "click",
            "click 10",
            "click 10 20 30",
            "click #",
            "click #a #",
            "click #a 3",
            "drop 10 20",
            "pan 1 2 3",
            "pinch #a",
            "wait soon",
            "type",
            "shot",
            "shot a/b",
            "nope",
        ] {
            assert!(parse(line, known).is_err(), "{line} parsed");
        }
    }

    #[test]
    fn a_script_error_names_its_line() {
        assert_eq!(parse_script("session\nclick 1", known).unwrap_err(), "line 2: `click 1`: expected `click <x> <y> | #<id>`");
    }

    #[test]
    fn a_spec_ends_in_a_shot_of_its_name() {
        assert_eq!(
            parse_spec("dark-chat=dark,session", known).unwrap(),
            vec![Action::Step("dark".into()), Action::Step("session".into()), Action::Shot("dark-chat".into())]
        );
        assert_eq!(parse_spec("empty", known).unwrap(), vec![Action::Shot("empty".into())]);
    }

    #[test]
    fn a_spec_step_that_needs_arguments_points_at_scripts() {
        assert!(parse_spec("typed=session,key", known).unwrap_err().contains("goes in a script"));
        assert!(parse_spec("a/b=session", known).is_err());
    }
}
