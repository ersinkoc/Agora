//! t-395 F6: the desktop shell removes its earlier notifications before showing one. In a process that is no app (this test, the node,
//! the hub) there is nothing to remove, and the call must do nothing: no crash, no error, on every system.

#[test]
fn clearing_notifications_outside_an_app_does_nothing() {
    agora_platform::clear_app_notifications();
    agora_platform::clear_app_notifications();
}
