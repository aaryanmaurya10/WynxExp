use std::ffi::{OsString, c_void};
use std::mem::size_of;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::Notify;
use tracing::{error, info, warn};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::core::PCWSTR;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::service_dispatcher;
use wynx_core::{IpcRequest, IpcResponse, PIPE_NAME, read_frame, write_frame};
use wynx_indexer::{IndexerConfig, IndexerEngine};

const SERVICE_NAME: &str = "WynxExpIndexer";
const SERVICE_TYPE: ServiceType = ServiceType::OWN_PROCESS;

#[derive(Parser)]
#[command(
    name = "wynx-service",
    version,
    author = wynx_core::WYNXEXP_AUTHOR,
    about = "WynxExp privileged NTFS MFT/USN indexer broker"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run interactively in the foreground (useful for elevated testing without SCM)
    Console {
        /// Optional drive letter to restrict indexing (e.g. C)
        #[arg(short, long)]
        drive: Option<char>,
    },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "wynx_service=info,wynx_indexer=info".into()),
        )
        .init();

    let cli = Cli::parse();
    match cli.cmd {
        Some(Command::Console { drive }) => run_server_blocking(drive, None),
        None => {
            // Launched by the Windows Service Control Manager (SCM).
            if let Err(err) = service_dispatcher::start(SERVICE_NAME, ffi_service_main) {
                error!(error = %err, "Failed to start Windows Service dispatcher (pass `console` to run interactively)");
                return Err(err.into());
            }
            Ok(())
        }
    }
}

windows_service::define_windows_service!(ffi_service_main, service_main);

fn service_main(_arguments: Vec<OsString>) {
    let shutdown_notify = Arc::new(Notify::new());
    let shutdown_flag = Arc::new(AtomicBool::new(false));

    let notify_handler = Arc::clone(&shutdown_notify);
    let flag_handler = Arc::clone(&shutdown_flag);

    let event_handler = move |control_event| -> ServiceControlHandlerResult {
        match control_event {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                flag_handler.store(true, Ordering::SeqCst);
                notify_handler.notify_waiters();
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };

    let Ok(status_handle) = service_control_handler::register(SERVICE_NAME, event_handler) else {
        return;
    };

    let _ = status_handle.set_service_status(ServiceStatus {
        service_type: SERVICE_TYPE,
        current_state: ServiceState::StartPending,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::from_secs(10),
        process_id: None,
    });

    let _ = status_handle.set_service_status(ServiceStatus {
        service_type: SERVICE_TYPE,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    });

    let exit_code = match run_server_blocking(None, Some((shutdown_flag, shutdown_notify))) {
        Ok(()) => 0,
        Err(err) => {
            error!(error = %err, "Service runtime error");
            1
        }
    };

    let _ = status_handle.set_service_status(ServiceStatus {
        service_type: SERVICE_TYPE,
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(exit_code),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    });
}

fn run_server_blocking(
    drive_filter: Option<char>,
    shutdown: Option<(Arc<AtomicBool>, Arc<Notify>)>,
) -> Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("failed to initialize Tokio runtime")?;

    rt.block_on(async move {
        let engine = Arc::new(IndexerEngine::new());
        let engine_init = Arc::clone(&engine);

        // Build initial index in a blocking worker so pipe startup isn't delayed indefinitely,
        // or wait for initial scan before serving if fast.
        tokio::task::spawn_blocking(move || {
            let cfg = IndexerConfig {
                drive_filter,
                fallback_on_access_denied: true,
                watch_changes: true,
            };
            if let Err(err) = engine_init.index_system(&cfg) {
                error!(error = %err, "Initial index build failed");
            }
        });

        serve_named_pipe(engine, shutdown).await
    })
}

async fn serve_named_pipe(
    engine: Arc<IndexerEngine>,
    shutdown: Option<(Arc<AtomicBool>, Arc<Notify>)>,
) -> Result<()> {
    info!(pipe = PIPE_NAME, "Listening for WynxExp IPC clients");

    let mut is_first = true;
    loop {
        if let Some((ref flag, _)) = shutdown {
            if flag.load(Ordering::SeqCst) {
                break;
            }
        }

        let server = create_pipe_instance(is_first)?;
        is_first = false;

        if let Some((_, ref notify)) = shutdown {
            tokio::select! {
                res = server.connect() => {
                    res.context("named pipe connect failed")?;
                }
                _ = notify.notified() => {
                    break;
                }
            }
        } else {
            server.connect().await.context("named pipe connect failed")?;
        }

        let eng = Arc::clone(&engine);
        tokio::spawn(async move {
            if let Err(err) = handle_client(server, eng).await {
                warn!(error = %err, "IPC client session ended with error");
            }
        });
    }

    engine.stop_watchers();
    info!("WynxExp indexer service stopped cleanly");
    Ok(())
}

async fn handle_client(mut pipe: NamedPipeServer, engine: Arc<IndexerEngine>) -> Result<()> {
    while let Some(req) = read_frame::<_, IpcRequest>(&mut pipe).await? {
        let resp = match req {
            IpcRequest::Ping => IpcResponse::Pong {
                version: env!("CARGO_PKG_VERSION").to_string(),
                pid: std::process::id(),
            },
            IpcRequest::GetStats => IpcResponse::Stats(engine.stats()),
            IpcRequest::Search(query) => {
                let eng = Arc::clone(&engine);
                let outcome = tokio::task::spawn_blocking(move || eng.search(&query)).await?;
                IpcResponse::SearchResults {
                    elapsed_us: outcome.elapsed_us,
                    total_candidates: outcome.total_candidates,
                    matches: outcome.matches,
                }
            }
            IpcRequest::TriggerRescan { drive } => {
                let eng = Arc::clone(&engine);
                tokio::task::spawn_blocking(move || {
                    if let Some(d) = drive {
                        if let Err(err) = eng.index_volume_incremental(&format!("{d}:\\"), true) {
                            error!(drive = %d, error = %err, "Incremental drive rescan failed");
                        }
                    } else {
                        let cfg = IndexerConfig {
                            drive_filter: None,
                            fallback_on_access_denied: true,
                            watch_changes: true,
                        };
                        if let Err(err) = eng.index_system(&cfg) {
                            error!(error = %err, "Triggered rescan failed");
                        }
                    }
                });
                IpcResponse::RescanStarted
            }
        };

        write_frame(&mut pipe, &resp).await?;
    }
    Ok(())
}

/// Creates a Named Pipe server instance with a DACL allowing unprivileged Authenticated Users
/// (`AU`) to connect and issue queries while restricting full control to System/Admins.
fn create_pipe_instance(first: bool) -> Result<NamedPipeServer> {
    // SDDL: LocalSystem (GA), Built-in Admins (GA), Authenticated Users (GR | GW)
    const SDDL: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)";
    let mut sddl_w: Vec<u16> = SDDL.encode_utf16().collect();
    sddl_w.push(0);

    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl_w.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .context("ConvertStringSecurityDescriptorToSecurityDescriptorW failed")?;
    }

    let mut sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: false.into(),
    };

    let mut opts = ServerOptions::new();
    opts.first_pipe_instance(first);

    let pipe_res = unsafe {
        opts.create_with_security_attributes_raw(
            PIPE_NAME,
            (&mut sa as *mut SECURITY_ATTRIBUTES).cast::<c_void>(),
        )
    };

    unsafe {
        let _ = LocalFree(HLOCAL(sd.0));
    }

    pipe_res.context("failed to create NamedPipeServer instance")
}
