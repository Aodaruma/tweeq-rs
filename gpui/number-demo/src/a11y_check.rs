use std::collections::{BTreeMap, HashSet};

use gpui::{App, AppContext as _, Entity, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tweeq_gpui::{
    Code, ComplexField, ComplexInput, ModalForm, ModalRoot, ModalTab, ModalValues, PaneModal,
    PaneModalTabs, ParamId, ParamValue, TabItem,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM},
    UI::WindowsAndMessaging::{OBJID_CLIENT, SendMessageW, WM_GETOBJECT},
};

const EXPECTED: [&str; 9] = [
    "Shuffle color name",
    "Shuffle number",
    "Undo color shuffle",
    "Redo color shuffle",
    "Undo number shuffle",
    "Redo number shuffle",
    "Code",
    "Opacity",
    "Name",
];

pub(crate) fn verify(root: &Entity<ModalRoot>, window: &mut Window, cx: &mut App) {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window)
        .expect("test HWND")
        .as_raw()
    else {
        panic!("expected the hidden Windows test window");
    };
    assert!(window.is_a11y_enabled());
    // SAFETY: The handle belongs to this hidden window on its owning UI thread.
    // Request its own client accessibility tree without sending input or taking focus.
    unsafe {
        SendMessageW(
            HWND(handle.hwnd.get() as _),
            WM_GETOBJECT,
            None,
            Some(LPARAM(OBJID_CLIENT.0 as isize)),
        );
    }
    let first = inspect(&snapshot(window, cx), &EXPECTED);
    let second = inspect(&snapshot(window, cx), &EXPECTED);
    assert_eq!(
        first, second,
        "gallery controls changed their AccessKit identities on redraw"
    );
    println!(
        "AccessKit: {} unique nodes, {} stable gallery control IDs",
        second.0,
        second.1.len()
    );
    verify_modal(root, window, cx);
    cx.quit();
}

fn snapshot(window: &mut Window, cx: &mut App) -> String {
    window.refresh();
    window.draw(cx).clear(cx);
    assert!(
        window.is_a11y_active(),
        "WM_GETOBJECT did not activate the GPUI tree"
    );
    window.debug_a11y_tree_json().expect("active GPUI tree")
}

fn verify_modal(root: &Entity<ModalRoot>, window: &mut Window, cx: &mut App) {
    let field = ParamId::from_static("verify-modal-field");
    let code = cx.new(|cx| Code::new(field, "Custom code", |_| String::new(), window, cx));
    let tabs = cx.new(|cx| {
        PaneModalTabs::new(
            "Accessible settings",
            [
                ModalTab::form(
                    TabItem::new("Schema").with_id("tab-list"),
                    ModalForm::new(
                        [ComplexField::new(
                            field,
                            "Schema field",
                            ComplexInput::String,
                        )],
                        ModalValues::from([(field, ParamValue::String("before".into()))]),
                    ),
                ),
                ModalTab::content(TabItem::new("Custom"), move |_, _| code.clone()),
            ],
            None,
            window,
            cx,
        )
    });
    let pane = tabs.read(cx).pane();
    root.update(cx, |root, cx| {
        assert!(root.open(pane.clone(), None, window, cx))
    });
    let json = snapshot(window, cx);
    let labels = [
        "Accessible settings",
        "Schema",
        "Custom",
        "Schema field",
        "Cancel",
        "Done",
    ];
    let first = inspect(&json, &labels);
    assert!(json.contains("\"role\": \"Dialog\"") && !json.contains("Shuffle number"));
    assert_eq!(first, inspect(&snapshot(window, cx), &labels));

    let nested = cx.new(|cx| PaneModal::new("Accessible nested", cx).with_actions("Done"));
    root.update(cx, |root, cx| {
        assert!(root.open(nested.clone(), None, window, cx))
    });
    let json = snapshot(window, cx);
    inspect(&json, &["Accessible nested", "Cancel", "Done"]);
    assert!(!json.contains("Accessible settings"));
    root.update(cx, |root, cx| assert!(root.close(&nested, window, cx)));
    assert_eq!(first, inspect(&snapshot(window, cx), &labels));

    let tabs = tabs.read(cx).tabs();
    tabs.update(cx, |tabs, cx| tabs.set_active_id("custom", window, cx));
    let labels = ["Accessible settings", "Custom code", "Cancel", "Done"];
    let custom = inspect(&snapshot(window, cx), &labels);
    assert_eq!(custom, inspect(&snapshot(window, cx), &labels));
    println!(
        "AccessKit: modal dialog role, stable controls across redraw and nesting, inactive layers absent"
    );
}

fn inspect(json: &str, expected: &[&str]) -> (usize, BTreeMap<String, String>) {
    let mut ids = HashSet::new();
    let mut controls = BTreeMap::new();
    let mut id = None;
    // The GPUI diagnostic always prints each raw node ID before its ARIA fields.
    for line in json.lines().map(str::trim) {
        if let Some(next) = property(line, "accesskit_id") {
            assert!(ids.insert(next), "duplicate AccessKit ID: {next}");
            id = Some(next);
        } else if let Some(label) = property(line, "label").filter(|label| expected.contains(label))
        {
            let node = id.expect("ARIA label without a node ID");
            assert!(
                controls.insert(label.to_owned(), node.to_owned()).is_none(),
                "duplicate control: {label}"
            );
        }
    }
    for label in expected {
        assert!(
            controls.contains_key(*label),
            "missing accessible control: {label}"
        );
    }
    (ids.len(), controls)
}

fn property<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let line = line
        .strip_prefix('"')?
        .strip_prefix(key)?
        .strip_prefix("\": \"")?;
    line.trim_end_matches(',').strip_suffix('"')
}
