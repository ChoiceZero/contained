use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use contained_core::model::{
    AddAppInput, Bootstrap, ReleasePreview, SettingsPatch, SourceInspection, UpdateAppInput,
    UpdateProgress, UpdateSource,
};
use contained_core::storage::PlatformDirs;
use contained_core::{Error, Manager, Result as CoreResult};
use tauri::{AppHandle, Emitter, Manager as _, State};
use tauri_plugin_opener::OpenerExt;

type Library = Arc<Mutex<Manager>>;

fn lock(library: &Library) -> CoreResult<MutexGuard<'_, Manager>> {
    library
        .lock()
        .map_err(|_| Error::msg("The app library stopped responding. Restart Contained."))
}

/// Runs blocking work off the UI thread. Tasks lock the library only while they need it.
async fn blocking<T, F>(library: State<'_, Library>, task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&Library) -> CoreResult<T> + Send + 'static,
{
    let library = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || task(&library))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

/// Applies one change and returns the refreshed library.
async fn change<T, F>(library: State<'_, Library>, task: F) -> Result<Bootstrap, String>
where
    F: FnOnce(&mut Manager) -> CoreResult<T> + Send + 'static,
{
    blocking(library, |library| {
        let mut manager = lock(library)?;
        task(&mut manager)?;
        manager.bootstrap()
    })
    .await
}

#[tauri::command]
async fn bootstrap(library: State<'_, Library>) -> Result<Bootstrap, String> {
    change(library, |_| Ok(())).await
}

#[tauri::command]
async fn inspect_source(
    library: State<'_, Library>,
    path: String,
) -> Result<SourceInspection, String> {
    blocking(library, move |library| lock(library)?.inspect_source(&path)).await
}

#[tauri::command]
async fn add_app(library: State<'_, Library>, input: AddAppInput) -> Result<Bootstrap, String> {
    change(library, |manager| manager.add_app(input)).await
}

#[tauri::command]
async fn update_app(
    library: State<'_, Library>,
    id: String,
    patch: UpdateAppInput,
) -> Result<Bootstrap, String> {
    change(library, move |manager| manager.update_app(&id, patch)).await
}

#[tauri::command]
async fn launch_app(library: State<'_, Library>, id: String) -> Result<Bootstrap, String> {
    change(library, move |manager| manager.launch_app(&id)).await
}

#[tauri::command]
async fn set_hidden(
    library: State<'_, Library>,
    id: String,
    hidden: bool,
) -> Result<Bootstrap, String> {
    change(library, move |manager| manager.set_hidden(&id, hidden)).await
}

#[tauri::command]
async fn delete_app(
    library: State<'_, Library>,
    id: String,
    external_paths: Vec<String>,
) -> Result<Bootstrap, String> {
    change(library, move |manager| {
        manager.delete_app(&id, &external_paths)
    })
    .await
}

#[tauri::command]
async fn delete_data(
    library: State<'_, Library>,
    id: String,
    paths: Vec<String>,
) -> Result<Bootstrap, String> {
    change(library, move |manager| manager.delete_data(&id, &paths)).await
}

#[tauri::command]
async fn check_updates(
    library: State<'_, Library>,
    ids: Option<Vec<String>>,
) -> Result<Bootstrap, String> {
    blocking(library, move |library| {
        let (fetcher, targets) = {
            let manager = lock(library)?;
            (manager.fetcher(), manager.update_targets(ids.as_deref())?)
        };
        let checks = fetcher.check(&targets);
        let mut manager = lock(library)?;
        manager.store_checks(checks)?;
        manager.bootstrap()
    })
    .await
}

#[tauri::command]
async fn preview_release(
    library: State<'_, Library>,
    source: UpdateSource,
) -> Result<ReleasePreview, String> {
    blocking(library, |library| {
        let fetcher = lock(library)?.fetcher();
        fetcher.preview(source)
    })
    .await
}

fn reporter(app: AppHandle) -> impl FnMut(UpdateProgress) {
    move |progress| {
        let _ = app.emit("update-progress", progress);
    }
}

#[tauri::command]
async fn install_release(
    app: AppHandle,
    library: State<'_, Library>,
    name: String,
    source: UpdateSource,
) -> Result<Bootstrap, String> {
    blocking(library, move |library| {
        let fetcher = lock(library)?.fetcher();
        let staged = fetcher.fetch("new", None, &source, &mut reporter(app))?;
        let mut manager = lock(library)?;
        manager.finish_install(&name, source, staged)?;
        manager.bootstrap()
    })
    .await
}

#[tauri::command]
async fn install_update(
    app: AppHandle,
    library: State<'_, Library>,
    id: String,
) -> Result<Bootstrap, String> {
    blocking(library, move |library| {
        let (fetcher, (source, version)) = {
            let mut manager = lock(library)?;
            (manager.fetcher(), manager.update_request(&id)?)
        };
        let staged = fetcher.fetch(&id, Some(&version), &source, &mut reporter(app))?;
        let mut manager = lock(library)?;
        manager.finish_update(&id, staged)?;
        manager.bootstrap()
    })
    .await
}

#[tauri::command]
async fn update_settings(
    library: State<'_, Library>,
    patch: SettingsPatch,
) -> Result<Bootstrap, String> {
    change(library, |manager| manager.update_settings(patch)).await
}

#[tauri::command]
async fn clear_events(library: State<'_, Library>) -> Result<Bootstrap, String> {
    change(library, |manager| manager.clear_events()).await
}

#[tauri::command]
async fn open_folder(
    app: AppHandle,
    library: State<'_, Library>,
    path: String,
) -> Result<(), String> {
    blocking(library, move |library| {
        lock(library)?.openable(&path)?;
        app.opener()
            .open_path(path, None::<&str>)
            .map_err(|err| Error::msg(err.to_string()))
    })
    .await
}

/// Two windows on one library could delete each other's downloads. Holds until the file closes.
fn only_instance(data_dir: &Path) -> CoreResult<File> {
    std::fs::create_dir_all(data_dir)?;
    let file = File::create(data_dir.join("lock"))?;
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => Err(Error::msg("Contained is already open")),
        // Some network drives have no locks. That is no reason to stay closed.
        _ => Ok(file),
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir: PathBuf = app.path().app_data_dir()?;
            app.manage(only_instance(&data_dir)?);
            let manager = Manager::open(data_dir, PlatformDirs::from_system()?)?;
            app.manage::<Library>(Arc::new(Mutex::new(manager)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            inspect_source,
            add_app,
            update_app,
            launch_app,
            set_hidden,
            delete_app,
            delete_data,
            check_updates,
            preview_release,
            install_release,
            install_update,
            update_settings,
            clear_events,
            open_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while running Contained");
}
