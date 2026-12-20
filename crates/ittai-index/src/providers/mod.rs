//! Launcher result providers: apps, settings, files and instant answers.

pub mod answers;
pub mod apps;
pub mod desktop;
pub mod files;
pub mod settings;

pub use answers::AnswersProvider;
pub use apps::AppProvider;
pub use files::FilesProvider;
pub use settings::SettingsProvider;
