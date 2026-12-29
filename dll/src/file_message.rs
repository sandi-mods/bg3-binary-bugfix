//! An error message about a file and a web page. Behind the file's name is a link that shows the file in its
//! folder. The page's address is a link, and behind it is one that copies it.

use crate::task_dialog::{self, TaskDialog};
use crate::win::{self, Handle};
use std::path::Path;

pub const ISSUES_PAGE: &str = "https://github.com/sandi-mods/bg3-binary-bugfix/issues";

const SHOW_IN_FOLDER: &str = "folder";
const OPEN_PAGE: &str = "page";
const COPY_ADDRESS: &str = "copy";

pub struct FileMessage<'a> {
    pub title: &'a str,
    /// Names the file and the page.
    pub text: &'a str,
    pub file: &'a Path,
    pub page: &'a str,
}

impl FileMessage<'_> {
    /// As `TaskDialog::show`.
    pub fn show_error(&self) -> bool {
        TaskDialog {
            title: self.title,
            text: &self.text_with_links("Copy"),
            icon: task_dialog::ERROR_ICON,
            button: None,
            on_link: &|window, action| unsafe { self.on_link(window, action) },
        }
        .show()
    }

    fn text_with_links(&self, copy_label: &str) -> String {
        let link = |action: &str, label: &str| format!("<a href=\"{action}\">{label}</a>");
        let file_name = self.file.file_name().unwrap_or_default().to_string_lossy();
        let file_links = format!("{file_name}   {}", link(SHOW_IN_FOLDER, "Show in folder"));
        let page_links = format!("{}   {}", link(OPEN_PAGE, self.page), link(COPY_ADDRESS, copy_label));
        self.text.replace(&*file_name, &file_links).replace(self.page, &page_links)
    }

    unsafe fn on_link(&self, window: Handle, action: &str) {
        if action == COPY_ADDRESS {
            if win::copy_text(window, self.page) {
                task_dialog::change_text(window, &self.text_with_links("Copied"));
            }
            return;
        }
        win::stop_staying_on_top(window); // or it could cover what opens
        if action == SHOW_IN_FOLDER {
            win::show_in_folder(self.file);
        } else {
            win::open_page(self.page);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_links_are_behind_the_file_and_the_page() {
        let file = Path::new(r"C:\reports\one.log");
        let message = FileMessage { title: "", text: "Send one.log to:\nhttps://a.b", file, page: "https://a.b" };
        let expected = "Send one.log   <a href=\"folder\">Show in folder</a> to:\n\
            <a href=\"page\">https://a.b</a>   <a href=\"copy\">Copy</a>";
        assert_eq!(message.text_with_links("Copy"), expected);
    }
}
