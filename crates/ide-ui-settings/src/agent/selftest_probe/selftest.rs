use objc2::DefinedClass;

use crate::agent::{AgentSettings, List};

/// The rows the table of `list` shows.
pub(crate) fn rows(owner: &AgentSettings, list: List) -> Vec<Vec<String>> {
    (0..owner.count(list))
        .map(|row| {
            (0..)
                .map_while(|column| owner.cell_text(list, row, column))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Adds an endpoint as the add sheet does.
pub(crate) fn add_endpoint(owner: &AgentSettings, kind: ide_agent::ProviderKind, name: &str, address: &str) {
    owner.add_endpoint(kind, name, address);
}

/// Keeps `key` for the endpoint in row `row`, as the key sheet does.
pub(crate) fn set_key(owner: &AgentSettings, row: usize, key: &str) {
    let endpoint = owner.ivars().endpoints.borrow().get(row).cloned();
    if let Some(endpoint) = endpoint {
        owner.store_key(&endpoint, key);
    }
}

/// Picks the endpoint in row `row` for new threads, as the popup does.
pub(crate) fn choose_endpoint(owner: &AgentSettings, row: usize) {
    if let Some(views) = owner.ivars().views.get() {
        views.endpoint.selectItemAtIndex(isize::try_from(row).unwrap_or(0));
    }
    owner.endpoint_chosen();
}

/// Adds folders for the sandbox as the open panel does.
pub(crate) fn add_folders(owner: &AgentSettings, folders: Vec<std::path::PathBuf>) {
    owner.add_folders(folders);
}

/// Selects row `row` of `list`, as a click on it does.
pub(crate) fn select(owner: &AgentSettings, list: List, row: usize) {
    if let Some(views) = owner.ivars().views.get() {
        let table = [&views.endpoints, &views.prices, &views.rules, &views.folders][list as usize];
        table.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(row), false);
    }
}

/// Removes the folder in row `row`, as selecting it and clicking "−" does.
pub(crate) fn remove_folder(owner: &AgentSettings, row: usize) {
    select(owner, List::Folders, row);
    owner.remove_selected(List::Folders);
}

/// Scrolls the tab down to the folders of the sandbox, for a picture.
pub(crate) fn reveal_folders(owner: &AgentSettings) {
    if let Some(views) = owner.ivars().views.get()
        && let Some(scroll) = views.folders.enclosingScrollView()
    {
        scroll.scrollRectToVisible(scroll.bounds());
    }
}

/// The model the combo box shows and the line under the providers.
pub(crate) fn shown(owner: &AgentSettings) -> (String, String) {
    owner.ivars().views.get().map_or_else(Default::default, |views| {
        (
            views.model.stringValue().to_string(),
            views.status.stringValue().to_string(),
        )
    })
}
