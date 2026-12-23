use laravel::config::Section;

/// Who may create an account.
#[derive(Debug, Clone, Section)]
pub struct Accounts {
    /// Whether everyone may register. Otherwise only people with an invitation may, and whoever
    /// creates the first account.
    #[env("REGISTRATION_OPEN", default = true)]
    pub registration_open: bool,
}
