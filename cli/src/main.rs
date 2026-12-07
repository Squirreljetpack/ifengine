use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod game_wrapper;
mod render;

use game_wrapper::ActiveGame;

const DEFAULT_STATE_FILE: &str = ".ifengine_state.json";

#[derive(Parser)]
#[command(
    name = "ifengine-cli",
    version,
    about = "Minimal interactive frontend and playtesting harness for ifengine stories",
    after_help = "Stories: chant, forest, saltwrack, test_story"
)]
struct Cli {
    /// Path to the state file
    #[arg(
        long,
        global = true,
        env = "IFENGINE_STATE",
        default_value = DEFAULT_STATE_FILE,
        value_name = "PATH"
    )]
    state: PathBuf,

    /// Output raw structured JSON instead of formatted text
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Launch a continuous interactive session
    #[command(visible_aliases = ["repl", "interactive"])]
    Play {
        /// Story to play
        #[arg(default_value = "chant")]
        story: String,
    },
    /// Start a new game and display its first page
    New {
        /// Story to restart (default: the saved story, else chant)
        story: Option<String>,
    },
    /// Start a story directly at a page, e.g. `start p_the_last_governess`
    Start {
        /// Page function name, or the full registered id
        /// (`chant::act1::p_the_last_governess`)
        page: String,
    },
    /// Follow a choice or link by integer index
    Choose {
        /// Index of the interactable to follow
        index: usize,
    },
    /// Display the current page and available choices
    View,
    /// Perform a global state action (e.g. inventory, money, lives, give, take, set)
    #[command(visible_aliases = ["act", "do"])]
    Action {
        /// Action name
        name: String,
        /// Action arguments
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Export the current game state to a path
    Save {
        /// Destination path
        path: PathBuf,
    },
    /// Load game state from a path
    Load {
        /// Source path
        path: PathBuf,
    },
    /// Run a headless simulation exploring story branches
    #[command(visible_aliases = ["sim"])]
    Simulate {
        /// Story to simulate
        #[arg(default_value = "chant")]
        story: String,
        /// Maximum branch depth to explore
        depth: Option<usize>,
    },
}

fn load_state(path: &Path) -> Result<ActiveGame, String> {
    if !path.exists() {
        return Err(format!(
            "No game state found at '{}'. Please start a new game first using 'ifengine-cli new [story]'.",
            path.display()
        ));
    }
    let data = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read state file '{}': {e}", path.display()))?;
    serde_json::from_str(&data)
        .map_err(|e| format!("Failed to deserialize game state from '{}': {e}", path.display()))
}

fn save_state(path: &Path, game: &ActiveGame) -> Result<(), String> {
    let data = serde_json::to_string_pretty(game)
        .map_err(|e| format!("Failed to serialize game state: {e}"))?;
    fs::write(path, data)
        .map_err(|e| format!("Failed to write state file '{}': {e}", path.display()))?;
    Ok(())
}

fn output_game_view(game: &mut ActiveGame, json: bool, notice: Option<&str>) -> Result<(), String> {
    let story = game.story_name();
    let view = game
        .view()
        .map_err(|e| format!("Error rendering page view: {e:?}"))?;
    let status = game.status_summary();

    if json {
        let mut val = render::render_view_to_json(story, &status, &view);
        if let Some(msg) = notice {
            val["notice"] = serde_json::Value::String(msg.to_string());
        }
        println!("{}", serde_json::to_string_pretty(&val).unwrap());
    } else {
        if let Some(msg) = notice {
            println!(">>> {msg}\n");
        }
        let rendered = render::render_view_to_text(story, &status, &view);
        print!("{rendered}");
    }

    Ok(())
}

/// Renders the current page with `notice` and persists the game to `state_file`.
fn finish_turn(game: &mut ActiveGame, state_file: &Path, json: bool, notice: &str) -> ExitCode {
    if let Err(err) = output_game_view(game, json, Some(notice)) {
        eprintln!("{err}");
        return ExitCode::FAILURE;
    }

    if let Err(err) = save_state(state_file, game) {
        eprintln!("Error saving state: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

fn perform_choice(game: &mut ActiveGame, chosen_index: usize) -> Result<String, String> {
    let view = game
        .view()
        .map_err(|e| format!("Error rendering view: {e:?}"))?;

    let interactables = view.interactables_flat::<false>();
    if interactables.is_empty() {
        return Err(format!(
            "No interactable choices or links available on current page '{}'.",
            view.pageid.0
        ));
    }

    if chosen_index >= interactables.len() {
        return Err(format!(
            "Choice index {chosen_index} out of range (available: 0..{}).",
            interactables.len()
        ));
    }

    let chosen_interactable = interactables[chosen_index];
    let chosen_label = chosen_interactable.content().to_string();

    game.interact(chosen_interactable)
        .map_err(|e| format!("Error executing interaction: {e:?}"))?;

    Ok(format!("Chose [{chosen_index}]: '{chosen_label}'"))
}

fn run_repl(state_file: &Path, json: bool, story: &str) -> ExitCode {
    use std::io::{self, BufRead, Write};

    let mut game = match load_state(state_file) {
        Ok(game) => game,
        Err(_) => match ActiveGame::new_story(story) {
            Ok(game) => game,
            Err(err) => {
                eprintln!("Error: {err}");
                return ExitCode::FAILURE;
            }
        },
    };

    println!("=== Welcome to ifengine-cli Interactive Session ===");
    println!("Type an integer choice index. Type 'help' for commands, 'quit' to exit.\n");
    if let Err(e) = output_game_view(&mut game, json, None) {
        eprintln!("{e}");
    }

    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();

    loop {
        print!("> ");
        let _ = io::stdout().flush();

        let line = match lines.next() {
            Some(Ok(l)) => l.trim().to_string(),
            Some(Err(e)) => {
                eprintln!("Input error: {e}");
                break;
            }
            None => break,
        };

        if line.is_empty() {
            continue;
        }

        let parts: Vec<&str> = line.split_whitespace().collect();
        let cmd = parts[0].to_lowercase();

        match cmd.as_str() {
            "quit" => {
                println!("Saving state to '{}' and exiting.", state_file.display());
                let _ = save_state(state_file, &game);
                break;
            }
            "help" | "h" => {
                println!("Interactive Commands:");
                println!("  <index>             Make a choice or follow link");
                println!("  view                Reprint current page and choices");
                println!("  inventory / i [...] Toggle or view inventory");
                println!("  action / a <name>   Run cheat or state action (lives, money, give, take)");
                println!("  new [story]         Restart game");
                println!("  save [path]         Save progress");
                println!("  load [path]         Load progress");
                println!("  quit                Save progress and exit\n");
            }
            "view" => {
                let _ = output_game_view(&mut game, json, None);
            }
            "inventory" | "i" => {
                let mode = parts.get(1).copied().unwrap_or("toggle");
                match game.apply_action("inventory", &[mode.to_string()]) {
                    Ok(msg) => {
                        let _ = output_game_view(&mut game, json, Some(&msg));
                        let _ = save_state(state_file, &game);
                    }
                    Err(err) => println!("Error: {err}"),
                }
            }
            "new" => {
                let story = parts.get(1).copied().unwrap_or_else(|| game.story_name());
                match ActiveGame::new_story(story) {
                    Ok(new_g) => {
                        game = new_g;
                        let notice = format!("Started new game of '{story}'");
                        let _ = output_game_view(&mut game, json, Some(&notice));
                        let _ = save_state(state_file, &game);
                    }
                    Err(e) => println!("Error: {e}"),
                }
            }
            "save" => {
                let path = parts
                    .get(1)
                    .map(PathBuf::from)
                    .unwrap_or_else(|| state_file.to_path_buf());
                match save_state(&path, &game) {
                    Ok(()) => println!("Saved to '{}'.", path.display()),
                    Err(e) => println!("Error saving: {e}"),
                }
            }
            "load" => {
                let path = parts
                    .get(1)
                    .map(PathBuf::from)
                    .unwrap_or_else(|| state_file.to_path_buf());
                match load_state(&path) {
                    Ok(loaded) => {
                        game = loaded;
                        let notice = format!("Loaded state from '{}'", path.display());
                        let _ = output_game_view(&mut game, json, Some(&notice));
                    }
                    Err(e) => println!("Error loading: {e}"),
                }
            }
            "action" | "a" => {
                if parts.len() < 2 {
                    println!("Usage: action <name> [args...]");
                } else {
                    let name = parts[1];
                    let args: Vec<String> = parts[2..].iter().map(|s| s.to_string()).collect();
                    match game.apply_action(name, &args) {
                        Ok(msg) => {
                            let _ = output_game_view(&mut game, json, Some(&msg));
                            let _ = save_state(state_file, &game);
                        }
                        Err(e) => println!("Action error: {e}"),
                    }
                }
            }
            _ => {
                if let Ok(idx) = line.parse::<usize>() {
                    match perform_choice(&mut game, idx) {
                        Ok(notice) => {
                            let _ = output_game_view(&mut game, json, Some(&notice));
                            let _ = save_state(state_file, &game);
                        }
                        Err(err) => {
                            println!("Error: {err}");
                        }
                    }
                } else {
                    println!(
                        "Invalid input: enter an integer choice index [0, 1...] or a command like 'view', 'inventory', 'action', 'quit'."
                    );
                }
            }
        }
    }

    ExitCode::SUCCESS
}

fn command_new(state_file: &Path, json: bool, story: Option<String>) -> ExitCode {
    let story = match story {
        Some(story) => story,
        None => load_state(state_file)
            .map(|game| game.story_name().to_string())
            .unwrap_or_else(|_| "chant".to_string()),
    };

    let mut game = match ActiveGame::new_story(&story) {
        Ok(game) => game,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let notice = format!(
        "Started new game of '{story}' (saved to {})",
        state_file.display()
    );
    finish_turn(&mut game, state_file, json, &notice)
}

fn command_start(state_file: &Path, json: bool, page: &str) -> ExitCode {
    let mut game = match ActiveGame::new_story_at(page) {
        Ok(game) => game,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let notice = format!(
        "Started '{}' at page '{page}' (saved to {})",
        game.story_name(),
        state_file.display()
    );
    finish_turn(&mut game, state_file, json, &notice)
}

fn command_view(state_file: &Path, json: bool) -> ExitCode {
    let mut game = match load_state(state_file) {
        Ok(game) => game,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::FAILURE;
        }
    };

    if let Err(err) = output_game_view(&mut game, json, None) {
        eprintln!("{err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

fn command_choose(state_file: &Path, json: bool, chosen_index: usize) -> ExitCode {
    let mut game = match load_state(state_file) {
        Ok(game) => game,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let notice = match perform_choice(&mut game, chosen_index) {
        Ok(notice) => notice,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };

    finish_turn(&mut game, state_file, json, &notice)
}

fn command_action(state_file: &Path, json: bool, name: &str, args: &[String]) -> ExitCode {
    let mut game = match load_state(state_file) {
        Ok(game) => game,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let notice = match game.apply_action(name, args) {
        Ok(msg) => msg,
        Err(err) => {
            eprintln!("Action error: {err}");
            return ExitCode::FAILURE;
        }
    };

    finish_turn(&mut game, state_file, json, &notice)
}

fn command_save(state_file: &Path, dest: &Path) -> ExitCode {
    let game = match load_state(state_file) {
        Ok(game) => game,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::FAILURE;
        }
    };

    if let Err(err) = save_state(dest, &game) {
        eprintln!("Error saving state: {err}");
        return ExitCode::FAILURE;
    }

    println!("Game state successfully saved to '{}'.", dest.display());
    ExitCode::SUCCESS
}

fn command_load(state_file: &Path, json: bool, src: &Path) -> ExitCode {
    let mut game = match load_state(src) {
        Ok(game) => game,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let notice = format!("Loaded game state from '{}'", src.display());
    finish_turn(&mut game, state_file, json, &notice)
}

fn command_simulate(story: &str, depth: Option<usize>) -> ExitCode {
    let game = match ActiveGame::new_story(story) {
        Ok(game) => game,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let depth_str = depth
        .map(|d| format!(" (max depth: {d})"))
        .unwrap_or_default();
    println!("Simulating story '{story}'{depth_str}...");
    let report = game.simulate(depth);
    println!("Simulation Complete for '{}':", report.story);
    println!("  Reachable pages recorded: {}", report.total_pages_visited);
    println!("  Branch endpoints reached: {}", report.endpoints);
    if report.errors.is_empty() {
        println!("  Errors encountered: None");
    } else {
        println!("  Errors ({}):", report.errors.len());
        for e in &report.errors {
            println!("    - {e}");
        }
    }

    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            let _ = err.print();
            return if err.use_stderr() {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            };
        }
    };

    let state_file = cli.state;
    let json = cli.json;

    match cli.command {
        None => command_view(&state_file, json),
        Some(Command::Play { story }) => run_repl(&state_file, json, &story),
        Some(Command::New { story }) => command_new(&state_file, json, story),
        Some(Command::Start { page }) => command_start(&state_file, json, &page),
        Some(Command::Choose { index }) => command_choose(&state_file, json, index),
        Some(Command::View) => command_view(&state_file, json),
        Some(Command::Action { name, args }) => command_action(&state_file, json, &name, &args),
        Some(Command::Save { path }) => command_save(&state_file, &path),
        Some(Command::Load { path }) => command_load(&state_file, json, &path),
        Some(Command::Simulate { story, depth }) => command_simulate(&story, depth),
    }
}
