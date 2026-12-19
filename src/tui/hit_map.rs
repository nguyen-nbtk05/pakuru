use ratatui::layout::{Position, Rect};

/// Interactive action triggered by a mouse click on a rendered UI region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickAction {
    GoHome,
    SubmitUrl,
    QueueUrl,
    ClearQueue,
    ToggleWatchClipboard,
    OpenHistory,
    HistorySelectRow(usize),
    SelectChoice(usize),
    TogglePlaylistItem(usize),
    PlaylistSelectAll,
    PlaylistSkipDownloaded,
    PlaylistSingleVideo,
    OpenChapterPicker,
    ToggleChapterItem(usize),
    ChapterSelectAll,
    CyclePreset,
    CycleCookies,
    CycleContainer,
    CycleSubtitles,
    CycleSponsorBlock,
    ToggleEmbedTags,
    TogglePlaylistSubfolder,
    CycleFilenameTemplate,
    EditClipSection,
    EditOutDir,
    FolderSelectRow(usize),
    FolderJumpPreset(usize),
    FolderConfirmCurrent,
    FolderNativeBrowse,
    FolderStartNew,
    FolderStartEdit,
    FolderToggleHidden,
    OpenFolder,
    PlayFile,
    CopyPath,
    ShrinkVideo(u64),
    RetryFailed,
    RetryIpv4,
    RetryWithoutCookies,
    UpdateYtDlp,
    Confirm,
    BackOrCancel,
    CycleTheme,
    UpdateNotice,
    Quit,
}

/// Records clickable `Rect` bounds captured during widget rendering.
#[derive(Debug, Default, Clone)]
pub struct HitMap {
    targets: Vec<(Rect, ClickAction)>,
}

impl HitMap {
    pub fn clear(&mut self) {
        self.targets.clear();
    }

    pub fn push(&mut self, rect: Rect, action: ClickAction) {
        if rect.width > 0 && rect.height > 0 {
            self.targets.push((rect, action));
        }
    }

    pub fn hit_test(&self, col: u16, row: u16) -> Option<ClickAction> {
        let pos = Position::new(col, row);
        self.targets
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(pos))
            .map(|(_, action)| *action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_tests_recorded_rects_with_topmost_priority() {
        let mut map = HitMap::default();
        map.push(Rect::new(10, 5, 20, 3), ClickAction::GoHome);
        map.push(Rect::new(12, 6, 5, 1), ClickAction::SubmitUrl);

        assert_eq!(map.hit_test(10, 5), Some(ClickAction::GoHome));
        assert_eq!(map.hit_test(14, 6), Some(ClickAction::SubmitUrl));
        assert_eq!(map.hit_test(5, 5), None);

        map.clear();
        assert_eq!(map.hit_test(10, 5), None);
    }
}
