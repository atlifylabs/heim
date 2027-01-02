//! Foreground Android control plane. No application sync runs here.
use boltffi::*;
boltffi::scaffolding!();

#[data]
#[derive(Clone, Debug)]
pub struct ManagerError {
    pub message: String,
}

#[export]
pub fn manage_home(
    data_dir: String,
    action: String,
    input: String,
) -> Result<String, ManagerError> {
    let home = atlify_heim::Home::new(std::path::Path::new(&data_dir), atlify_heim::App::Heim);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| ManagerError {
            message: "Runtime unavailable".into(),
        })?
        .block_on(home.manager_action(&action, input))
        .map_err(|_| ManagerError {
            message: "Could not complete this request".into(),
        })
}
