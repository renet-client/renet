//! What `CEditor` reaches of `CGameClient::m_LocalServer`
//! (`components/local_server.h`), and `CEditor::TestMapLocally`
//! (`quick_actions.cpp`).

use renet_client::Client;
use renet_ui::UiCtx;

use crate::editor::{Editor, POPEVENT_RESTART_SERVER};
use crate::file_browser::split_file_extension;

/// `CLocalServer` as the editor uses it; the game client owns it and lends
/// it to the editor for the duration of each editor call.
pub trait EditorLocalServer {
    /// `IsServerRunning()`.
    fn is_server_running(&mut self, client: &mut Client) -> bool;
    /// `RunServer(vpArguments)`.
    fn run_server(&mut self, client: &mut Client, arguments: &[&str]) -> bool;
    /// `KillServer()`.
    fn kill_server(&mut self, client: &mut Client);
    /// `Connect()`.
    fn connect(&mut self);
}

impl Editor {
    /// Runs `f` with the game client's local server lent to the editor.
    pub fn with_local_server<R>(
        &mut self,
        local_server: &mut (dyn EditorLocalServer + 'static),
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let prev = self
            .local_server
            .replace(std::ptr::NonNull::from(local_server));
        let r = f(self);
        self.local_server = prev;
        r
    }

    /// `pGameClient->m_LocalServer`.
    #[allow(clippy::mut_from_ref)]
    pub(crate) fn local_server(&self) -> &mut dyn EditorLocalServer {
        let ls = self
            .local_server
            .expect("editor used outside of a game client call");
        // SAFETY: set by `with_local_server` from a `&mut` that outlives the
        // call and is not used by the caller meanwhile.
        unsafe { &mut *ls.as_ptr() }
    }

    /// `m_LocalServer.IsServerRunning()`.
    pub(crate) fn local_server_is_running(&self) -> bool {
        let client = self.client();
        self.local_server().is_server_running(client)
    }

    /// `m_LocalServer.KillServer()`.
    pub(crate) fn local_server_kill(&self) {
        let client = self.client();
        self.local_server().kill_server(client);
    }

    /// `TestMapLocally`.
    pub(crate) fn test_map_locally(&mut self, ui: &mut UiCtx<'_>) {
        let filename = self.map().filename.clone();
        let Some(filename_no_maps) = filename.strip_prefix("maps/") else {
            self.show_file_dialog_error(
                ui,
                "The map isn't saved in the maps/ folder. It must be saved there to load on the server.",
            );
            return;
        };

        let filename_no_ext = split_file_extension(filename_no_maps).to_owned();

        if self.client().rcon_authed()
            && renet_net::addr::net_addr_is_local(&self.client().server_address())
        {
            self.on_close();
            self.config_mut().cl_editor = 0;
            let map_change = format!("change_map {filename_no_ext}");
            self.client().rcon(&map_change);
            return;
        }

        if self.local_server_is_running() {
            self.popup_event_type = POPEVENT_RESTART_SERVER;
            self.popup_event_activated = true;
        } else {
            let map_change = format!("change_map {filename_no_ext}");
            let client = self.client();
            if self
                .local_server()
                .run_server(client, &["sv_register 0", &map_change])
            {
                self.on_close();
                self.config_mut().cl_editor = 0;
                self.local_server().connect();
            } else {
                self.show_file_dialog_error(ui, "Local server could not be started.");
            }
        }
    }
}
