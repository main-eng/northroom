//! Hears when this computer's networks change: a cable or a Wi-Fi joined or left, a new address, or
//! the computer waking. A host that was out of reach may be in reach then, so it is dialled again
//! at once rather than when its turn comes.

use iroh::Watcher as _;
use tokio::sync::oneshot;

/// Calls what it was given at each change, until it is dropped.
pub struct Networks {
    /// Ends the thread when it goes.
    _ends: oneshot::Sender<()>,
}

impl Networks {
    /// Starts calling `changed`, on a thread of its own. Where the system can't say, it is never
    /// called.
    pub fn watch(changed: impl Fn() + Send + 'static) -> Self {
        let (ends, ended) = oneshot::channel();
        let started = std::thread::Builder::new()
            .name("northroom-networks".to_owned())
            .spawn(move || {
                let runtime = match crate::runtime() {
                    Ok(runtime) => runtime,
                    Err(failed) => {
                        eprintln!("computers\tnetworks are not watched: {failed}");
                        return;
                    }
                };
                runtime.block_on(async {
                    tokio::select! {
                        _ = ended => {}
                        () = tell(&changed) => {}
                    }
                });
            });
        if let Err(failed) = started {
            eprintln!("computers\tnetworks are not watched: {failed}");
        }
        Self { _ends: ends }
    }
}

async fn tell(changed: &impl Fn()) {
    let monitor = match netwatch::netmon::Monitor::new().await {
        Ok(monitor) => monitor,
        Err(failed) => {
            eprintln!("computers\tnetworks are not watched: {failed}");
            return;
        }
    };
    let mut state = monitor.interface_state();
    while state.updated().await.is_ok() {
        changed();
    }
}
