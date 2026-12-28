//! The two programs, as `./compare` and `./bench` start them.

use std::process::{Command, Output};

/// Runs a program. For another processor, `./platforms` says in EMULATOR what has to start it.
fn run(program: &str, arguments: &[&str]) -> Output {
    let emulator = std::env::var("EMULATOR").unwrap_or_default();
    let mut words = emulator.split_whitespace().chain([program]);
    Command::new(words.next().unwrap()).args(words).args(arguments).output().unwrap()
}

fn printed(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

const COMPARE: &str = env!("CARGO_BIN_EXE_compare");
const TIME: &str = env!("CARGO_BIN_EXE_time");

/// MPFR's program prints the same hashes, because it makes the same numbers and gets the same results.
#[test]
fn times_come_with_a_hash_of_the_results() {
    let hashes = [
        ("add", "7ae8e2537219b52b"),
        ("to_decimal", "de6a5ffa13bf8531"),
        ("to_double", "4207d9d7a902c965"),
    ];
    for (name, hash) in hashes {
        let line = printed(&run(TIME, &[name, "53", "0"]));
        let parts: Vec<&str> = line.split_whitespace().collect();
        assert!(parts[0].parse::<f64>().unwrap() > 0.0, "{line}");
        assert_eq!(parts[2], hash, "{name}");
    }
    assert_eq!(run(TIME, &["nothing", "53", "0"]).status.code(), Some(3));
}

#[test]
fn the_same_seed_gives_the_same_hash() {
    let ask = |seed| printed(&run(COMPARE, &["200", seed, "all"]));
    assert_eq!(ask("1"), ask("1"));
    assert_ne!(ask("1"), ask("2"));
}

/// This judge answers every question with zeros: no numbers, no flags and no text.
#[cfg(unix)]
#[test]
fn a_wrong_answer_is_found_and_the_question_made_short() {
    let judge = ["sh", "-c", "cat /dev/zero & exec cat > /dev/null"];
    let output = run(COMPARE, &[["5", "1", "add"].as_slice(), &judge].concat());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = printed(&output);
    assert!(text.contains("add: 5 of 5 differ"), "{text}");
    // Nothing but the shortest question is left: 1 + 1 with a precision of one bit.
    assert!(text.contains("DIFFERENT: add to 1 bits"), "{text}");
    assert_eq!(text.matches("\n    0x.8p1 (1 bits)").count(), 2, "{text}");
}

#[test]
fn an_unknown_function_is_named() {
    let output = run(COMPARE, &["5", "1", "add,frobnicate"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("frobnicate"), "{output:?}");
}

#[cfg(unix)]
#[test]
fn a_judge_that_stops_is_no_agreement() {
    assert_eq!(run(COMPARE, &["5", "1", "add", "false"]).status.code(), Some(2));
}
