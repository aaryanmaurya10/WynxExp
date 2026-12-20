use std::io::{self, Write};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use tokio::net::windows::named_pipe::ClientOptions;
use wynx_core::{
    FileMatch, IndexStats, IpcRequest, IpcResponse, PIPE_NAME, SearchQuery, read_frame, write_frame,
};
use wynx_indexer::{IndexerConfig, IndexerEngine};

#[derive(Parser)]
#[command(
    name = "wynx-cli",
    version,
    author = wynx_core::WYNXEXP_AUTHOR,
    about = "WynxExp MFT/USN indexer CLI & search benchmark"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Scan drives or a specific directory in-process and drop into interactive search
    Scan {
        /// Restrict system scan to a single drive letter (e.g. C)
        #[arg(short, long)]
        drive: Option<char>,
        /// Scan a specific directory path via jwalk instead of full-volume MFT
        #[arg(short, long)]
        path: Option<String>,
        /// Run a one-shot query immediately after scanning instead of entering REPL
        #[arg(short, long)]
        query: Option<String>,
        /// Max results to display per query
        #[arg(short, long, default_value_t = 25)]
        limit: usize,
        /// Disable USN/directory watching
        #[arg(long)]
        no_watch: bool,
    },
    /// Query the running `wynx-service` over the Named Pipe
    Query {
        /// Search expression (supports ext:rs, in:path, type:file|dir, fuzzy:..., regex:...)
        expression: String,
        #[arg(short, long, default_value_t = 25)]
        limit: usize,
    },
    /// Fetch index statistics from the running `wynx-service`
    Stats,
    /// Interactive search REPL connected to `wynx-service`
    Repl {
        #[arg(short, long, default_value_t = 25)]
        limit: usize,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "wynx_cli=info,wynx_indexer=info".into()),
        )
        .init();

    let cli = Cli::parse();
    match cli.command {
        Command::Scan {
            drive,
            path,
            query,
            limit,
            no_watch,
        } => {
            let engine = IndexerEngine::new();
            let stats = if let Some(dir) = path {
                engine.index_directory(&dir, !no_watch)?
            } else {
                let cfg = IndexerConfig {
                    drive_filter: drive,
                    fallback_on_access_denied: true,
                    watch_changes: !no_watch,
                };
                engine.index_system(&cfg)?
            };

            print_stats(&stats);

            if let Some(q_str) = query {
                let q = SearchQuery::parse(&q_str).with_limit(limit);
                let out = engine.search(&q);
                print_matches(out.elapsed_us, out.total_candidates, &out.matches);
            } else {
                run_local_repl(&engine, limit)?;
            }
            engine.stop_watchers();
        }
        Command::Stats => {
            match send_ipc(IpcRequest::GetStats).await? {
                IpcResponse::Stats(stats) => print_stats(&stats),
                other => bail!("unexpected IPC response: {other:?}"),
            }
        }
        Command::Query { expression, limit } => {
            let q = SearchQuery::parse(&expression).with_limit(limit);
            match send_ipc(IpcRequest::Search(q)).await? {
                IpcResponse::SearchResults {
                    elapsed_us,
                    total_candidates,
                    matches,
                } => print_matches(elapsed_us, total_candidates, &matches),
                other => bail!("unexpected IPC response: {other:?}"),
            }
        }
        Command::Repl { limit } => {
            run_ipc_repl(limit).await?;
        }
    }

    Ok(())
}

async fn send_ipc(req: IpcRequest) -> Result<IpcResponse> {
    let mut client = ClientOptions::new()
        .open(PIPE_NAME)
        .with_context(|| format!("failed to connect to {PIPE_NAME}; is wynx-service running?"))?;
    write_frame(&mut client, &req).await?;
    let resp: Option<IpcResponse> = read_frame(&mut client).await?;
    resp.context("IPC server closed connection before replying")
}

fn run_local_repl(engine: &IndexerEngine, limit: usize) -> Result<()> {
    println!("\nInteractive search ready. Operators: ext:rs, in:path, type:file|dir, fuzzy:pat, regex:pat");
    println!("Commands: :stats | :bench | :quit\n");

    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        print!("wynx> ");
        io::stdout().flush()?;
        line.clear();
        if stdin.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed {
            ":q" | ":quit" | "exit" => break,
            ":stats" => print_stats(&engine.stats()),
            ":bench" => run_benchmark(engine),
            _ => {
                let q = SearchQuery::parse(trimmed).with_limit(limit);
                let out = engine.search(&q);
                print_matches(out.elapsed_us, out.total_candidates, &out.matches);
            }
        }
    }
    Ok(())
}

async fn run_ipc_repl(limit: usize) -> Result<()> {
    println!("\nConnected to wynx-service ({PIPE_NAME}). Commands: :stats | :quit\n");
    let mut client = ClientOptions::new()
        .open(PIPE_NAME)
        .with_context(|| format!("failed to connect to {PIPE_NAME}"))?;

    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        print!("wynx-ipc> ");
        io::stdout().flush()?;
        line.clear();
        if stdin.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed {
            ":q" | ":quit" | "exit" => break,
            ":stats" => {
                write_frame(&mut client, &IpcRequest::GetStats).await?;
                if let Some(IpcResponse::Stats(s)) = read_frame(&mut client).await? {
                    print_stats(&s);
                }
            }
            _ => {
                let q = SearchQuery::parse(trimmed).with_limit(limit);
                let wall = Instant::now();
                write_frame(&mut client, &IpcRequest::Search(q)).await?;
                if let Some(IpcResponse::SearchResults {
                    elapsed_us,
                    total_candidates,
                    matches,
                }) = read_frame(&mut client).await?
                {
                    println!("(IPC round-trip: {:.2} ms)", wall.elapsed().as_secs_f64() * 1000.0);
                    print_matches(elapsed_us, total_candidates, &matches);
                }
            }
        }
    }
    Ok(())
}

fn run_benchmark(engine: &IndexerEngine) {
    let probes = [
        "main",
        "ext:rs cargo",
        "fuzzy:wnxind",
        "regex:^.*\\.toml$",
        "type:dir src",
    ];
    println!("\n--- Search Latency Benchmark ---");
    for p in probes {
        let q = SearchQuery::parse(p).with_limit(50);
        let out = engine.search(&q);
        println!(
            "  {p:<24} -> {:>6.2} ms ({} candidates, {} returned)",
            out.elapsed_us as f64 / 1000.0,
            out.total_candidates,
            out.matches.len()
        );
    }
    println!("--------------------------------\n");
}

fn print_stats(stats: &IndexStats) {
    let mem_mib = stats.estimated_memory_bytes as f64 / (1024.0 * 1024.0);
    let arena_mib = stats.name_arena_bytes as f64 / (1024.0 * 1024.0);
    println!("\n=== WynxExp Index Telemetry ===");
    println!(
        "  Entries:   {} ({} files, {} dirs)",
        stats.total_entries, stats.total_files, stats.total_directories
    );
    println!("  Memory:    {mem_mib:.2} MiB total ({arena_mib:.2} MiB filename arena)");
    println!("  Scan time: {} ms", stats.initial_scan_ms);
    println!("  USN events processed: {}", stats.usn_events_processed);
    for v in &stats.volumes {
        println!(
            "  Volume [{}] {} ({}) | entries: {} | USN active: {} (last_usn={}) | {} ms",
            v.id,
            v.root,
            v.kind.as_str(),
            v.entry_count,
            v.usn_active,
            v.last_usn,
            v.scan_ms
        );
    }
    println!("===============================\n");
}

fn print_matches(elapsed_us: u64, total_candidates: usize, matches: &[FileMatch]) {
    println!(
        "Found {total_candidates} matches in {:.2} ms (showing {}):",
        elapsed_us as f64 / 1000.0,
        matches.len()
    );
    for m in matches {
        let kind = if m.flags.is_dir() { "DIR " } else { "FILE" };
        println!("  [{kind}] (score={:>5}) {}", m.score, m.full_path);
    }
}
