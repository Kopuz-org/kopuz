use futures::channel::oneshot;
use gpui_kit::{App, AsyncApp};

use crate::Notices;

/// What was chosen in the system's file dialog; dismissing it chooses nothing, and one that cannot open says why.
pub async fn picked<T>(
    dialog: oneshot::Receiver<anyhow::Result<Option<T>>>,
    cx: &mut AsyncApp,
) -> Option<T> {
    match dialog.await {
        Ok(Ok(chosen)) => chosen,
        Ok(Err(error)) => {
            tracing::warn!(%error, "could not open the file dialog");
            cx.update(|cx| say_failed(&error, cx));
            None
        }
        Err(_) => None,
    }
}

fn say_failed(error: &anyhow::Error, cx: &mut App) {
    let error = format!("{error:#}").into();
    Notices::error(i18n::t_with("file_dialog_failed", &[("error", error)]), cx);
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    async fn only_a_dialog_that_cannot_open_is_reported(cx: &mut TestAppContext) {
        // The link talks to its tokio runtime from another thread, which the test scheduler refuses by default.
        cx.executor().allow_parking();
        cx.update(|cx| {
            let nowhere = link::Address::Socket("/nonexistent/kopuz.sock".into());
            link::init(nowhere, false, cx).expect("an unconnected link");
            crate::init(cx);
        });
        let said =
            |cx: &mut TestAppContext| cx.update(|cx| Notices::global(cx).read(cx).history().len());
        let before = said(cx);

        let (send, dialog) = oneshot::channel();
        let _ = send.send(Ok(None::<()>));
        assert!(picked(dialog, &mut cx.to_async()).await.is_none());
        assert_eq!(said(cx), before, "a dismissed dialog");

        let (send, dialog) = oneshot::channel::<anyhow::Result<Option<()>>>();
        let _ = send.send(Err(anyhow::anyhow!("no portal")));
        assert!(picked(dialog, &mut cx.to_async()).await.is_none());
        assert_eq!(said(cx), before + 1, "a dialog that cannot open");
    }
}
