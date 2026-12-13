//! The bridge between GPUI and the Kremvax library.
//!
//! The library is async and runs on tokio, which nostr-sdk needs. GPUI runs
//! its own executor on the main thread. So a tokio runtime runs on two
//! background threads for the whole life of the program:
//!
//! 1. A screen starts a command with [`run`]: the command's future is
//!    spawned on the tokio runtime.
//! 2. A GPUI task on the main thread awaits the tokio task's `JoinHandle`,
//!    which can be awaited from any executor.
//! 3. When it finishes, the GPUI task hands the result to the screen, which
//!    redraws.
//!
//! While a command runs, the main thread is free, so the window stays
//! responsive during a slow sync. Dropping the returned [`Task`] drops the
//! result; the command itself still finishes on the runtime.

use std::future::Future;
use std::sync::{Arc, OnceLock};

use gpui_kit::*;
use kremvax_client::{Kremvax, Paths, Result};

/// The tokio runtime the library's futures run on.
pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("kremvax-tokio")
            .enable_all()
            .build()
            .expect("could not start the tokio runtime")
    })
}

/// Run `job` on the tokio runtime, then `done` with its result on the main
/// thread, if the view still exists.
pub fn run<V, R, Fut>(
    cx: &mut Context<V>,
    job: Fut,
    done: impl FnOnce(&mut V, R, &mut Context<V>) + 'static,
) -> Task<()>
where
    V: 'static,
    Fut: Future<Output = R> + Send + 'static,
    R: Send + 'static,
{
    let handle = runtime().spawn(job);
    cx.spawn(async move |this, cx| match handle.await {
        Ok(result) => {
            let _ = this.update(cx, |view, cx| done(view, result, cx));
        }
        Err(e) => eprintln!("kremvax-gui: a background job failed: {e}"),
    })
}

/// [`run`], for results that need the window, such as to change an input.
pub fn run_in<V, R, Fut>(
    window: &Window,
    cx: &mut Context<V>,
    job: Fut,
    done: impl FnOnce(&mut V, R, &mut Window, &mut Context<V>) + 'static,
) -> Task<()>
where
    V: 'static,
    Fut: Future<Output = R> + Send + 'static,
    R: Send + 'static,
{
    let handle = runtime().spawn(job);
    cx.spawn_in(window, async move |this, cx| match handle.await {
        Ok(result) => {
            let _ = this.update_in(cx, |view, window, cx| done(view, result, window, cx));
        }
        Err(e) => eprintln!("kremvax-gui: a background job failed: {e}"),
    })
}

/// One identity, shared by the screens and the commands they run.
#[derive(Clone)]
pub struct Backend {
    kremvax: Arc<Kremvax>,
}

impl Backend {
    /// Open an existing identity. Blocks briefly while the stores open.
    pub fn open(paths: Paths) -> Result<Self> {
        runtime().block_on(Kremvax::open(paths)).map(Self::from)
    }

    pub fn kremvax(&self) -> &Arc<Kremvax> {
        &self.kremvax
    }

    /// [`run`] a command that uses the library.
    pub fn run<V, R, Fut>(
        &self,
        cx: &mut Context<V>,
        job: impl FnOnce(Arc<Kremvax>) -> Fut,
        done: impl FnOnce(&mut V, R, &mut Context<V>) + 'static,
    ) -> Task<()>
    where
        V: 'static,
        Fut: Future<Output = R> + Send + 'static,
        R: Send + 'static,
    {
        run(cx, job(self.kremvax.clone()), done)
    }

    /// [`run_in`] a command that uses the library.
    pub fn run_in<V, R, Fut>(
        &self,
        window: &Window,
        cx: &mut Context<V>,
        job: impl FnOnce(Arc<Kremvax>) -> Fut,
        done: impl FnOnce(&mut V, R, &mut Window, &mut Context<V>) + 'static,
    ) -> Task<()>
    where
        V: 'static,
        Fut: Future<Output = R> + Send + 'static,
        R: Send + 'static,
    {
        run_in(window, cx, job(self.kremvax.clone()), done)
    }
}

impl From<Kremvax> for Backend {
    fn from(kremvax: Kremvax) -> Self {
        Self {
            kremvax: Arc::new(kremvax),
        }
    }
}
