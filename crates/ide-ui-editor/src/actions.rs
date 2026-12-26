//! What the menus, the status bar and the editor's own later calls ask of it: each action goes to the part that does it.

use ide_document::lines::LineCommand;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, define_class};
use objc2_foundation::NSObjectProtocol;

use crate::view::EditorTextView;

define_class!(
    // SAFETY: The text view may be subclassed and `EditorActions` does not implement Drop.
    /// The editor's text view with every action of its own, which all begin with `ide`.
    #[unsafe(super(EditorTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEEditorActions"]
    pub(crate) struct EditorActions;

    unsafe impl NSObjectProtocol for EditorActions {}

    impl EditorActions {
        #[unsafe(method(ideFitWidthDue))]
        fn fit_width_due(&self) {
            self.guarded((), || crate::wrapping::fit_width_due(self));
        }

        #[unsafe(method(ideFold:))]
        fn fold_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::fold::fold_at_cursor(self));
        }

        #[unsafe(method(ideUnfold:))]
        fn unfold_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::fold::unfold_at_cursor(self));
        }

        #[unsafe(method(ideFoldAll:))]
        fn fold_all_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::fold::fold_all(self));
        }

        #[unsafe(method(ideUnfoldAll:))]
        fn unfold_all_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::fold::unfold_all(self));
        }

        #[unsafe(method(ideGrowSelection:))]
        fn grow_selection_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::structure::grow(self));
        }

        #[unsafe(method(ideShrinkSelection:))]
        fn shrink_selection_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::structure::shrink(self));
        }

        #[unsafe(method(ideAddCaretAbove:))]
        fn add_caret_above(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::multi::add_vertical(self, true));
        }

        #[unsafe(method(ideAddCaretBelow:))]
        fn add_caret_below(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::multi::add_vertical(self, false));
        }

        #[unsafe(method(ideAddNextOccurrence:))]
        fn add_next_occurrence(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::multi::add_next_occurrence(self));
        }

        #[unsafe(method(ideSelectAllOccurrences:))]
        fn select_all_occurrences(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::multi::select_all_occurrences(self));
        }

        #[unsafe(method(ideMoveLinesUp:))]
        fn move_lines_up(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lines::run(self, LineCommand::MoveUp));
        }

        #[unsafe(method(ideMoveLinesDown:))]
        fn move_lines_down(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lines::run(self, LineCommand::MoveDown));
        }

        #[unsafe(method(ideDuplicateLines:))]
        fn duplicate_lines(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lines::run(self, LineCommand::Duplicate));
        }

        #[unsafe(method(ideDeleteLines:))]
        fn delete_lines(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lines::run(self, LineCommand::Delete));
        }

        #[unsafe(method(ideJoinLines:))]
        fn join_lines(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lines::run(self, LineCommand::Join));
        }

        #[unsafe(method(ideSortLines:))]
        fn sort_lines(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lines::run(self, LineCommand::SortAscending));
        }

        #[unsafe(method(ideSortLinesDescending:))]
        fn sort_lines_descending(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lines::run(self, LineCommand::SortDescending));
        }

        #[unsafe(method(ideRemoveRepeatedLines:))]
        fn remove_repeated_lines(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lines::run(self, LineCommand::RemoveRepeated));
        }

        #[unsafe(method(ideSave:))]
        fn save_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::saving::save_formatted(self));
        }

        #[unsafe(method(ideSaveAs:))]
        fn save_as_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::saving::save_soon(self, true));
        }

        #[unsafe(method(ideAutoSaveRested))]
        fn auto_save_rested(&self) {
            self.guarded((), || crate::auto_save::rested(self));
        }

        #[unsafe(method(ideAutoSaveLeft))]
        fn auto_save_left(&self) {
            self.guarded((), || crate::auto_save::left_for_good(self));
        }

        #[unsafe(method(ideToggleComment:))]
        fn toggle_comment(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::editing::toggle_comment(self));
        }

        #[unsafe(method(ideGoToLine:))]
        fn go_to_line(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::editing::go_to_line(self));
        }

        #[unsafe(method(ideMarkdown:))]
        fn markdown(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let tag = sender
                    .and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>())
                    .map_or(0, |item| item.tag());
                crate::markdown::perform(self, tag);
            });
        }

        #[unsafe(method(ideShowPreview:))]
        fn show_preview(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::host::toggle_preview(self));
        }

        #[unsafe(method(ideRevertHunk:))]
        fn revert_hunk(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::changes::revert(self));
        }

        #[unsafe(method(ideStageHunk:))]
        fn stage_hunk(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::changes::stage(self));
        }

        #[unsafe(method(ideUnstageHunk:))]
        fn unstage_hunk(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::changes::unstage(self));
        }

        #[unsafe(method(ideOpenPageInBrowserTab:))]
        fn open_page_in_browser_tab(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::host::tools().open_page(self));
        }

        #[unsafe(method(ideTestRunAtLine:))]
        fn test_run_at_line(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let line = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>()).map_or(-1, |i| i.tag());
                if let Ok(line) = usize::try_from(line) {
                    crate::host::tools().run_test(self, line, false);
                }
            });
        }

        #[unsafe(method(ideTestDebugAtLine:))]
        fn test_debug_at_line(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let line = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>()).map_or(-1, |i| i.tag());
                if let Ok(line) = usize::try_from(line) {
                    crate::host::tools().run_test(self, line, true);
                }
            });
        }

        #[unsafe(method(ideIndentMenu:))]
        fn indent_menu(&self, sender: Option<&AnyObject>) {
            self.guarded((), || crate::indent::show_menu(self, sender));
        }

        #[unsafe(method(ideSetIndent:))]
        fn set_indent(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let tag = sender
                    .and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>())
                    .map_or(0, |item| item.tag());
                crate::indent::choose(self, tag);
            });
        }
    }

    #[cfg(feature = "lsp")]
    impl EditorActions {
        #[unsafe(method(ideBreadcrumbs))]
        fn breadcrumbs(&self) {
            self.guarded((), || crate::lsp::status::refresh(self.editor()));
        }

        #[unsafe(method(ideInlayHints))]
        fn inlay_hints(&self) {
            self.guarded((), || crate::lsp::inlay::request(self.editor()));
        }

        #[unsafe(method(ideToggleInlayHints:))]
        fn toggle_inlay_hints(&self, _sender: Option<&AnyObject>) {
            self.guarded((), crate::lsp::inlay::toggle);
        }

        #[unsafe(method(ideToggleInlayHintsLanguage:))]
        fn toggle_inlay_hints_language(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                if let Some(language) = crate::lsp::inlay::language(self.editor()) {
                    crate::lsp::inlay::toggle_language(&language);
                }
            });
        }

        #[unsafe(method(ideComplete:))]
        fn complete_action(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let view: &objc2_app_kit::NSTextView = self;
                // SAFETY: The system's own action, which takes any sender; the editor's override asks the servers first.
                unsafe { view.complete(sender) };
            });
        }

        #[unsafe(method(ideEditSnippets:))]
        fn edit_snippets_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::edit_snippets(self.editor()));
        }

        #[unsafe(method(ideHover:))]
        fn hover_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::hover_at_cursor(self.editor()));
        }

        #[unsafe(method(ideDefinition:))]
        fn definition_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::definition(self.editor()));
        }

        #[unsafe(method(ideReferences:))]
        fn references_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::references(self.editor()));
        }

        #[unsafe(method(ideImplementation:))]
        fn implementation_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::go_to(self.editor(), crate::lsp::Goto::Implementation));
        }

        #[unsafe(method(ideTypeDefinition:))]
        fn type_definition_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::go_to(self.editor(), crate::lsp::Goto::TypeDefinition));
        }

        #[unsafe(method(ideDeclaration:))]
        fn declaration_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::go_to(self.editor(), crate::lsp::Goto::Declaration));
        }

        #[unsafe(method(ideCallHierarchy:))]
        fn call_hierarchy_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::call_hierarchy(self.editor()));
        }

        #[unsafe(method(ideTypeHierarchy:))]
        fn type_hierarchy_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::type_hierarchy(self.editor()));
        }

        #[unsafe(method(ideSymbols:))]
        fn symbols_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::symbols(self.editor()));
        }

        #[unsafe(method(ideRename:))]
        fn rename_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::rename(self.editor()));
        }

        #[unsafe(method(ideFormat:))]
        fn format_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::format(self.editor(), None));
        }

        #[unsafe(method(ideQuickFix:))]
        fn quick_fix_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                crate::selection::settled(self);
                crate::lsp::code_actions(self.editor(), crate::lsp::ActionKind::Fixes);
            });
        }

        #[unsafe(method(ideRefactor:))]
        fn refactor_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                crate::selection::settled(self);
                crate::lsp::code_actions(self.editor(), crate::lsp::ActionKind::Refactor);
            });
        }

        #[unsafe(method(ideSourceActions:))]
        fn source_actions(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                crate::selection::settled(self);
                crate::lsp::code_actions(self.editor(), crate::lsp::ActionKind::Source);
            });
        }

        #[unsafe(method(ideSignatureHelp:))]
        fn signature_help_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || {
                crate::selection::settled(self);
                crate::lsp::signature_help(self.editor());
            });
        }

        #[unsafe(method(ideNextProblem:))]
        fn next_problem_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::next_problem(self.editor(), true));
        }

        #[unsafe(method(idePreviousProblem:))]
        fn previous_problem_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::next_problem(self.editor(), false));
        }

        #[unsafe(method(ideLspAction:))]
        fn lsp_action(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::lsp::status_action(self.editor()));
        }

        #[unsafe(method(ideJumpToOffset:))]
        fn jump_to_offset(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                let tag = sender
                    .and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>())
                    .map_or(0, |item| item.tag());
                crate::lsp::jump_to(self.editor(), usize::try_from(tag).unwrap_or(0));
            });
        }

        #[unsafe(method(ideHoverRest))]
        fn hover_rest(&self) {
            self.guarded((), || crate::lsp::hover_rest(self.editor()));
        }

        #[unsafe(method(ideDecorate))]
        fn decorate(&self) {
            self.guarded((), || crate::lsp::paint_due(self.editor()));
        }

        #[unsafe(method(ideActionsMoved))]
        fn actions_moved(&self) {
            self.guarded((), || crate::lsp::actions_moved(self.editor()));
        }

        #[unsafe(method(ideLspRefresh))]
        fn lsp_refresh(&self) {
            self.guarded((), || crate::lsp::refresh(self.editor()));
        }
    }

    impl EditorActions {
        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameHover))]
        fn blame_hover(&self) {
            self.guarded((), || crate::blame::hover_rest(self));
        }

        #[cfg(feature = "lsp")]
        #[unsafe(method(ideInsets))]
        fn insets(&self) {
            self.guarded((), || crate::insets::settle(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameRest))]
        fn blame_rest(&self) {
            self.guarded((), || crate::blame::rest(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideToggleBlameAtLineEnd:))]
        fn toggle_blame_at_line_end(&self, _sender: Option<&AnyObject>) {
            self.guarded((), crate::blame::toggle_line_end);
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideToggleBlameColumn:))]
        fn toggle_blame_column(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame_column::toggle_column(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideShowLineBlame:))]
        fn show_line_blame(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::show_for_cursor(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameCopyHash:))]
        fn blame_copy_hash(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::copy_hash(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameShowInGraph:))]
        fn blame_show_in_graph(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::show_in_graph(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameShowDiff:))]
        fn blame_show_diff(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::show_diff(self));
        }

        #[cfg(feature = "prediction")]
        #[unsafe(method(idePredict))]
        fn predict(&self) {
            self.guarded((), || crate::predict::request(self));
        }

        #[cfg(feature = "rewrite")]
        #[unsafe(method(ideRewrite:))]
        fn rewrite(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::rewrite::open(self));
        }

        #[cfg(feature = "rewrite")]
        #[unsafe(method(ideRewriteControl:))]
        fn rewrite_control(&self, sender: Option<&AnyObject>) {
            self.guarded((), || crate::rewrite::perform(self, sender));
        }

        #[cfg(feature = "rewrite")]
        #[unsafe(method(ideRewriteFollow))]
        fn rewrite_follow(&self) {
            self.guarded((), || crate::rewrite::follow(self));
        }

        #[cfg(feature = "prediction")]
        #[unsafe(method(idePrediction:))]
        fn prediction(&self, sender: Option<&AnyObject>) {
            self.guarded((), || crate::predict::perform(self, sender));
        }

        #[unsafe(method(ideConflictDiff:))]
        fn conflict_diff(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::show_differences(self));
        }

        #[unsafe(method(ideConflictMerge:))]
        fn conflict_merge(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::merge(self));
        }

        #[unsafe(method(ideConflictLoad:))]
        fn conflict_load(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::load(self));
        }

        #[unsafe(method(ideConflictKeep:))]
        fn conflict_keep(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::keep(self));
        }

        #[unsafe(method(ideConflictSave:))]
        fn conflict_save(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::save(self));
        }

        #[unsafe(method(ideConflictClose:))]
        fn conflict_close(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::close(self));
        }

        #[unsafe(method(ideConflictNext:))]
        fn conflict_next(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::go_to_conflict(self, true));
        }

        #[unsafe(method(ideConflictPrevious:))]
        fn conflict_previous(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::go_to_conflict(self, false));
        }

        #[unsafe(method(ideGitConflictOurs:))]
        fn git_conflict_ours(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::choose_git(self, ide_document::git_conflict::Choice::Ours));
        }

        #[unsafe(method(ideGitConflictTheirs:))]
        fn git_conflict_theirs(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::choose_git(self, ide_document::git_conflict::Choice::Theirs));
        }

        #[unsafe(method(ideGitConflictBoth:))]
        fn git_conflict_both(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::choose_git(self, ide_document::git_conflict::Choice::Both));
        }

        #[unsafe(method(ideGitConflictBase:))]
        fn git_conflict_base(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::show_base(self));
        }

        #[unsafe(method(ideGitConflictResolved:))]
        fn git_conflict_resolved(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::mark_resolved(self));
        }

        #[unsafe(method(ideGitConflictDelete:))]
        fn git_conflict_delete(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::conflict::delete_file(self));
        }

        #[unsafe(method(ideConflictRecount))]
        fn conflict_recount(&self) {
            self.guarded((), || crate::conflict::recount(self));
        }

        #[unsafe(method(ideChooseEncoding:))]
        fn choose_encoding(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::encoding::choose(self));
        }

        #[unsafe(method(ideOpenWithEncoding:))]
        fn open_with_encoding(&self, sender: Option<&AnyObject>) {
            self.guarded((), || {
                if let Some(charset) = crate::encoding::chosen(sender) {
                    crate::encoding::open_with(self, charset);
                }
            });
        }

        #[unsafe(method(ideConvertToUtf8:))]
        fn convert_to_utf8(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::encoding::convert_to_utf8(self));
        }

        #[unsafe(method(ideCopyLineLink:))]
        fn copy_line_link(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::permalink::copy(self));
        }

        #[unsafe(method(ideShowFileHistory:))]
        fn show_file_history(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::file_history::show(self));
        }

        #[cfg(feature = "blame")]
        #[unsafe(method(ideBlameCopyLink:))]
        fn blame_copy_link(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::blame::copy_link(self));
        }

        #[unsafe(method(ideLocalHistory:))]
        fn local_history(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::local_history::show(self));
        }

        #[unsafe(method(ideGitMarks))]
        fn git_marks(&self) {
            self.guarded((), || crate::changes::compare(self));
        }

        #[unsafe(method(ideGitHead))]
        fn git_head(&self) {
            self.guarded((), || crate::changes::reload(self, false));
        }

        #[unsafe(method(ideRelayoutFolds))]
        fn relayout_folds(&self) {
            self.guarded((), || crate::fold::relayout(self));
        }

        #[unsafe(method(ideToggleWrap:))]
        fn toggle_wrap(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::wrapping::toggle_wrap(self));
        }

        #[unsafe(method(ideColorStep))]
        fn color_step(&self) {
            self.guarded((), || {
                if crate::highlight::step(self) {
                    crate::minimap::redraw(self);
                }
            });
        }

        #[unsafe(method(ideToggleVimMode:))]
        fn toggle_vim(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::vim::toggle(self.cx()));
        }

        #[unsafe(method(ideVimClose))]
        fn vim_close(&self) {
            self.guarded((), || crate::vim::close_due(self));
        }

        #[cfg(feature = "lsp")]
        #[unsafe(method(ideToggleDiagnosticsAtLineEnd:))]
        fn toggle_line_diagnostics(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::line_diagnostics::toggle(self.cx()));
        }

        #[cfg(feature = "sticky")]
        #[unsafe(method(ideStickyRefresh))]
        fn sticky_refresh(&self) {
            self.guarded((), || crate::sticky::refresh(self));
        }

        #[cfg(feature = "sticky")]
        #[unsafe(method(ideStickyEdited))]
        fn sticky_edited(&self) {
            self.guarded((), || crate::sticky::edited(self));
        }

        #[unsafe(method(ideSelectionSettled))]
        fn selection_settled_action(&self) {
            self.guarded((), || crate::selection::settled(self));
        }

        #[unsafe(method(ideWrapLongLines))]
        fn wrap_long_lines(&self) {
            self.guarded((), || crate::long_lines::wrap(self));
        }

        #[cfg(feature = "lsp")]
        #[unsafe(method(ideDiagnosticsRested))]
        fn diagnostics_rested(&self) {
            self.guarded((), || crate::line_diagnostics::refresh(self));
        }

        #[cfg(feature = "sticky")]
        #[unsafe(method(ideToggleStickyScroll:))]
        fn toggle_sticky(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::sticky::toggle(self.cx()));
        }

        #[cfg(feature = "minimap")]
        #[unsafe(method(ideFitMinimap))]
        fn fit_minimap(&self) {
            self.guarded((), || crate::minimap::fit(self));
        }

        #[cfg(feature = "minimap")]
        #[unsafe(method(ideToggleMinimap:))]
        fn toggle_minimap(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::minimap::toggle(self.cx()));
        }

        #[unsafe(method(ideToggleWhitespace:))]
        fn toggle_whitespace(&self, _sender: Option<&AnyObject>) {
            self.guarded((), || crate::whitespace::toggle(self.cx()));
        }
    }
);

impl EditorActions {
    /// The editor, for functions that take any kind of one.
    pub(crate) fn editor(&self) -> &EditorTextView {
        self
    }
}
