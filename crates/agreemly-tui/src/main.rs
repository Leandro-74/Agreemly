//! Standalone entry point for the Agreemly terminal interface.

use agreemly_core::Paths;
use agreemly_core::store::Store;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paths = Paths::discover()?;
    paths.ensure_workspace_dirs()?;
    let store = Store::new(&paths.db_path());
    store.initialize()?;
    agreemly_tui::run(paths, store)?;
    Ok(())
}
