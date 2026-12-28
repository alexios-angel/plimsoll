//! Asks Plimsoll and MPFR the same questions.
#![forbid(unsafe_code)]

use clap::{ArgMatches, arg, value_parser};
use plimsoll_base::Random;
use plimsoll_bench::operations::{OPERATIONS, Shape};
use plimsoll_bench::{Answer, Question, faults, hard, wire};
use plimsoll_number::{Context, Float, round};
use std::io::{BufReader, BufWriter, Write};
use std::process::{ChildStdin, ChildStdout, Command, ExitCode, Stdio};

/// The questions that are on their way at the same time. Too many would fill the pipes on both sides.
const GROUP: usize = 64;

type Failure = Box<dyn std::error::Error>;

struct Judge {
    questions: BufWriter<ChildStdin>,
    answers: BufReader<ChildStdout>,
}

impl Judge {
    fn new(command: &[String]) -> Result<Judge, Failure> {
        let mut child = Command::new(&command[0])
            .args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let questions = child.stdin.take().ok_or("the judge has no input")?;
        let answers = child.stdout.take().ok_or("the judge has no output")?;
        let mut judge = Judge {
            questions: BufWriter::with_capacity(1 << 20, questions),
            answers: BufReader::with_capacity(1 << 20, answers),
        };
        OPERATIONS.iter().try_for_each(|what| writeln!(judge.questions, "{}", what.name))?;
        writeln!(judge.questions)?;
        Ok(judge)
    }

    fn ask(&mut self, questions: &[Question]) -> Result<Vec<Answer>, Failure> {
        std::thread::scope(|scope| {
            let to = &mut self.questions;
            // The judge may answer before it has read all questions.
            let writer = scope.spawn(move || {
                to.write_all(&(questions.len() as u64).to_le_bytes())?;
                questions.iter().try_for_each(|question| wire::write(to, question))?;
                to.flush()
            });
            let answers = questions.iter().map(|_| wire::read(&mut self.answers));
            let answers = answers.collect::<std::io::Result<Vec<_>>>()?;
            writer.join().map_err(|_| "the writer failed")??;
            Ok(answers)
        })
    }

    fn agrees(&mut self, question: &Question) -> Result<bool, Failure> {
        let theirs = self.ask(std::slice::from_ref(question))?;
        let ours = question.answer();
        Ok(theirs[0] == ours || faults::find(question, &ours, &theirs[0]).is_some())
    }

    /// Makes a question shorter in many ways, as long as the answers still differ.
    fn shrink(&mut self, mut question: Question) -> Result<Question, Failure> {
        for _ in 0..200 {
            let mut has_changed = false;
            for shorter in simpler(&question) {
                if !self.agrees(&shorter)? {
                    question = shorter;
                    has_changed = true;
                    break;
                }
            }
            if !has_changed {
                break;
            }
        }
        Ok(question)
    }
}

/// Questions that are a little simpler than this one.
fn simpler(question: &Question) -> Vec<Question> {
    let mut list = Vec::new();
    let mut with = |change: &dyn Fn(&mut Question)| {
        let mut next = question.clone();
        change(&mut next);
        list.push(next);
    };
    for bits in [question.precision / 2, question.precision - 1] {
        if bits > 0 {
            with(&|q| q.precision = bits);
        }
    }
    for i in 0..question.floats.len() {
        let x = &question.floats[i];
        let smallest = x.min_precision().max(1);
        for bits in [x.precision() / 2, smallest, smallest - 1] {
            if bits > 0 && bits < x.precision() {
                let mut c = Context::new(bits).expect("not 0");
                c.exponents = question.range;
                if let Ok((shorter, _)) = round(x, &mut c)
                    && shorter.kind() == x.kind()
                {
                    with(&|q| q.floats[i] = shorter.clone());
                }
            }
        }
        if x.is_regular() && *x != Float::from(1) {
            with(&|q| q.floats[i] = Float::from(1));
        }
    }
    let has_base = matches!(OPERATIONS[question.operation].shape, Shape::Text | Shape::ToText);
    for i in usize::from(has_base)..2 {
        if question.integers[i] != 0 {
            with(&|q| q.integers[i] /= 2);
        }
    }
    list
}

/// Finds the question that has stopped the judge.
fn find_last(command: &[String], questions: &[Question], error: Failure) -> Failure {
    let Ok(mut judge) = Judge::new(command) else { return error };
    let stops = |question: &&Question| judge.ask(std::slice::from_ref(question)).is_err();
    match questions.iter().find(stops) {
        Some(question) => format!("the judge stopped at {question}").into(),
        None => error,
    }
}

/// The hash of FNV, by Fowler, Noll and Vo.
fn hash(mut before: u64, text: &str) -> u64 {
    for byte in text.bytes() {
        before = (before ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    }
    before
}

struct Count {
    asked: usize,
    hard: usize,
    wrong: usize,
}

fn command_line() -> clap::Command {
    clap::Command::new("compare")
        .about("Asks Plimsoll and MPFR the same questions, and prints how often they differ")
        .arg(arg!(<COUNT> "How many questions").value_parser(value_parser!(usize)))
        .arg(arg!(<SEED> "Where the random numbers start").value_parser(value_parser!(u64)))
        .arg(arg!(<NAMES> "Functions of MPFR with commas between them, or `all`"))
        .arg(
            arg!([COMMAND]... "Starts the judge, which reads questions and writes answers. Without it, only a hash \
                of Plimsoll's own answers is printed, which has to be the same on every machine")
            .trailing_var_arg(true)
            .allow_hyphen_values(true),
        )
}

fn run(arguments: &ArgMatches) -> Result<bool, Failure> {
    let count = *arguments.get_one::<usize>("COUNT").ok_or("COUNT is missing")?;
    let seed = *arguments.get_one::<u64>("SEED").ok_or("SEED is missing")?;
    let names = arguments.get_one::<String>("NAMES").ok_or("NAMES is missing")?;
    let command: Vec<String> = arguments.get_many("COMMAND").unwrap_or_default().cloned().collect();
    let place = |name: &str| {
        let found = OPERATIONS.iter().position(|what| what.name == name);
        found.ok_or_else(|| format!("no function to compare is called {name}"))
    };
    let chosen: Vec<usize> = if names == "all" {
        (0..OPERATIONS.len()).collect()
    } else {
        names.split(',').map(place).collect::<Result<_, _>>()?
    };
    let mut judge = if command.is_empty() { None } else { Some(Judge::new(&command)?) };
    let mut random = Random::new(seed);
    let mut counts: Vec<Count> =
        OPERATIONS.iter().map(|_| Count { asked: 0, hard: 0, wrong: 0 }).collect();
    let mut all = 0xcbf2_9ce4_8422_2325;
    let mut done = 0;
    let mut excused = vec![0; faults::FAULTS.len()];
    while done < count {
        let size = GROUP.min(count - done);
        let mut questions = Vec::with_capacity(size);
        for place in done..done + size {
            let made = hard::make(&mut random, chosen[place % chosen.len()]);
            let count = &mut counts[made.question.operation];
            count.asked += 1;
            count.hard += usize::from(made.is_hard);
            questions.push(made.question);
        }
        done += size;
        let ours: Vec<Answer> = questions.iter().map(Question::answer).collect();
        for answer in &ours {
            all = hash(all, &answer.to_string());
        }
        let Some(judge) = &mut judge else { continue };
        let theirs = match judge.ask(&questions) {
            Ok(theirs) => theirs,
            Err(error) => return Err(find_last(&command, &questions, error)),
        };
        for ((question, ours), theirs) in questions.into_iter().zip(ours).zip(theirs) {
            if ours == theirs {
                continue;
            }
            if let Some(fault) = faults::find(&question, &ours, &theirs) {
                excused[fault] += 1;
                continue;
            }
            let wrong = &mut counts[question.operation].wrong;
            *wrong += 1;
            if *wrong == 1 {
                let short = judge.shrink(question)?;
                let theirs = judge.ask(std::slice::from_ref(&short))?;
                println!(
                    "DIFFERENT: {short}\n  Plimsoll: {}\n  MPFR: {}\n",
                    short.answer(),
                    theirs[0]
                );
            }
        }
    }
    let is_right = report(&counts, all, judge.is_some());
    for (fault, count) in faults::FAULTS.iter().zip(excused).filter(|&(_, count)| count > 0) {
        println!("{count} times MPFR was wrong in {}: {}", fault.name, fault.proof);
    }
    Ok(is_right)
}

fn report(counts: &[Count], hash: u64, has_judge: bool) -> bool {
    let mut areas: Vec<&str> = OPERATIONS.iter().map(|what| what.area).collect();
    areas.dedup();
    let (mut asked, mut hard, mut wrong) = (0, 0, 0);
    if has_judge {
        println!("| Area | Functions | Questions | Hard ones | Different |\n|---|---|---|---|---|");
    }
    for area in areas {
        let own = || {
            counts
                .iter()
                .zip(OPERATIONS)
                .filter(|(count, what)| what.area == area && count.asked > 0)
        };
        let sum = |part: fn(&Count) -> usize| own().map(|(count, _)| part(count)).sum::<usize>();
        let line = [sum(|c| c.asked), sum(|c| c.hard), sum(|c| c.wrong)];
        (asked, hard, wrong) = (asked + line[0], hard + line[1], wrong + line[2]);
        if has_judge && line[0] > 0 {
            println!("| {area} | {} | {} | {} | {} |", own().count(), line[0], line[1], line[2]);
        }
    }
    let functions = counts.iter().filter(|count| count.asked > 0).count();
    if has_judge {
        println!("| **all** | {functions} | {asked} | {hard} | {wrong} |");
        for (count, what) in counts.iter().zip(OPERATIONS).filter(|(count, _)| count.wrong > 0) {
            println!("{}: {} of {} differ", what.name, count.wrong, count.asked);
        }
    }
    println!("hash of {asked} answers: {hash:016x}");
    wrong == 0
}

fn main() -> ExitCode {
    match run(&command_line().get_matches()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("compare: {error}");
            ExitCode::from(2)
        }
    }
}
