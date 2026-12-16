use gpui::{AnyWindowHandle, App, Entity, Render, Result, Task, Window, WindowOptions};

pub(crate) fn open_host_window<V: Render>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<Result<(AnyWindowHandle, Entity<V>)>> {
    #[cfg(feature = "kit")]
    {
        gpui_kit::open_window(options, cx, build)
    }
    #[cfg(not(feature = "kit"))]
    {
        let opening = cx.open_window(options, build);
        cx.spawn(async move |cx| {
            let handle = opening.await?;
            let view = cx.update(|cx| handle.entity(cx))?;
            Ok((handle.into(), view))
        })
    }
}

#[cfg(test)]
pub(crate) fn open_test_host<V: Render, T: 'static>(
    cx: &gpui::TestAppContext,
    options: WindowOptions,
    build: impl FnOnce(&mut Window, &mut App) -> (Entity<V>, T) + 'static,
) -> (AnyWindowHandle, Entity<V>, T) {
    let extras = std::rc::Rc::new(std::cell::RefCell::new(None));
    let output = extras.clone();
    let opening = cx.update(|cx| {
        #[cfg(feature = "kit")]
        gpui_kit::init(cx);
        open_host_window(options, cx, move |window, cx| {
            let (view, extras) = build(window, cx);
            output.replace(Some(extras));
            view
        })
    });
    let (window, view) = cx.foreground_executor().block_test(opening).unwrap();
    (window, view, extras.take().unwrap())
}
