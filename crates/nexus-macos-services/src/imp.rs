use std::path::PathBuf;
use std::sync::OnceLock;

use flume::Sender;
use nexus_process::launch_channel::LaunchMessage;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool};
use objc2::{ClassType, define_class, msg_send};
#[allow(deprecated)]
use objc2_app_kit::NSFilenamesPboardType;
use objc2_app_kit::{NSApplication, NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypeString};
use objc2_foundation::{MainThreadMarker, NSArray, NSObject, NSString, NSURL};

static LAUNCH_SENDER: OnceLock<Sender<LaunchMessage>> = OnceLock::new();
static SERVICES_PROVIDER: OnceLock<Retained<NexusServicesProvider>> = OnceLock::new();

/// Pick the first candidate that is an existing folder. Finder can send several selected items;
/// the service opens the first folder and ignores files and stale paths.
fn select_folder(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find(|path| path.is_dir())
}

fn parse_file_url(url: &str) -> Option<PathBuf> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    autoreleasepool(|_| {
        let string = NSString::from_str(trimmed);
        let parsed = NSURL::URLWithString(&string)?;
        parsed.path().map(|path| PathBuf::from(path.to_string()))
    })
}

fn folder_from_pasteboard(pboard: &NSPasteboard) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    // Finder publishes file selections as an NSArray of paths under NSFilenamesPboardType.
    #[allow(deprecated)]
    if let Some(property_list) = pboard.propertyListForType(unsafe { NSFilenamesPboardType })
        && let Ok(paths) = property_list.downcast::<NSArray>()
    {
        for index in 0..paths.count() {
            let item = paths.objectAtIndex(index);
            if let Ok(path) = item.downcast::<NSString>() {
                candidates.push(PathBuf::from(path.to_string()));
            }
        }
    }
    // Modern pasteboards also offer a single file URL and plain text. Accept both so dragging
    // a folder or invoking the service from a text selection still resolves an existing folder.
    if let Some(url) = pboard.stringForType(unsafe { NSPasteboardTypeFileURL })
        && let Some(path) = parse_file_url(&url.to_string())
    {
        candidates.push(path);
    }
    if let Some(text) = pboard.stringForType(unsafe { NSPasteboardTypeString }) {
        let text = text.to_string();
        let trimmed = text.trim();
        if !trimmed.is_empty() && !trimmed.contains('\n') {
            candidates.push(PathBuf::from(trimmed));
        }
    }
    select_folder(candidates)
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the provider has no ivars.
    #[unsafe(super(NSObject))]
    #[ivars = ()]
    #[name = "NexusServicesProvider"]
    struct NexusServicesProvider;

    impl NexusServicesProvider {
        // SAFETY: AppKit Services invokes `openTab:userData:error:` on the main thread with a
        // valid NSPasteboard; a null pasteboard returns false (service failed) instead of crashing.
        #[unsafe(method(openTab:userData:error:))]
        fn open_tab(
            &self,
            pboard: *mut NSPasteboard,
            _user_data: *mut NSString,
            _error: *mut *mut NSString,
        ) -> Bool {
            if pboard.is_null() {
                return Bool::NO;
            }
            let pboard = unsafe { &*pboard };
            let Some(directory) = folder_from_pasteboard(pboard) else {
                tracing::info!("Nexus Services request carried no existing folder");
                return Bool::NO;
            };
            let Some(sender) = LAUNCH_SENDER.get() else {
                return Bool::NO;
            };
            let forwarded = sender
                .send(LaunchMessage::OpenDirectory(directory.clone()))
                .is_ok();
            tracing::info!(
                cwd = %directory.display(),
                forwarded,
                "Nexus Services folder request"
            );
            Bool::from(forwarded)
        }
    }
);

/// Register `NexusServicesProvider` as the running application's services provider and return
/// the receiver the first window listens on for forwarded folders.
///
/// `AppKit`'s `servicesProvider` property is weak, so the provider is retained in a static for
/// the process lifetime.
pub fn install_services_provider() -> flume::Receiver<LaunchMessage> {
    let (sender, receiver) = flume::unbounded();
    let _ = LAUNCH_SENDER.set(sender);
    let Some(mtm) = MainThreadMarker::new() else {
        tracing::warn!("macOS services provider was not installed off the main thread");
        return receiver;
    };
    let provider: Retained<NexusServicesProvider> =
        unsafe { msg_send![NexusServicesProvider::class(), new] };
    let app = NSApplication::sharedApplication(mtm);
    let any: &AnyObject = unsafe { &*Retained::as_ptr(&provider).cast::<AnyObject>() };
    unsafe { app.setServicesProvider(Some(any)) };
    let _ = SERVICES_PROVIDER.set(provider);
    tracing::info!("installed the macOS Services provider (New Nexus Tab Here)");
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_folder_picks_the_first_existing_directory() {
        let temp = tempfile::tempdir().expect("tempdir");
        let file = temp.path().join("file.txt");
        std::fs::write(&file, "x").expect("write file");
        let nested = temp.path().join("project");
        std::fs::create_dir(&nested).expect("create folder");
        let missing = temp.path().join("missing");
        assert_eq!(
            select_folder(vec![file.clone(), missing.clone(), nested.clone()]),
            Some(nested.clone())
        );
        assert_eq!(select_folder(vec![file, missing]), None);
        assert_eq!(select_folder(Vec::<PathBuf>::new()), None);
    }

    #[test]
    fn parse_file_url_decodes_a_folder_url() {
        let temp = tempfile::tempdir().expect("tempdir");
        let folder = temp.path().join("my project");
        std::fs::create_dir(&folder).expect("create folder");
        let encoded = folder.to_string_lossy().replace(' ', "%20");
        let url = format!("file://{encoded}/");
        assert_eq!(parse_file_url(&url), Some(folder));
        assert_eq!(parse_file_url(""), None);
    }
}
