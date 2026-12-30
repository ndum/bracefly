//! What each command of a window does, wherever the keys are. A command of the text goes on to
//! that ([`super::handling`]), and one that a part of the window takes for itself, such as a
//! terminal, came there before.

use super::about::Own;
use super::chooser::Kind;
use super::naming::Naming;
use super::repository::accounts::Then;
use super::repository::branches::Purpose;
use super::{Workspace, earlier};
use crate::frame::Viewport;
use crate::ui::{Command, Event, Platform};

impl Workspace {
    /// Runs `command` if it is one of the window; returns whether the window changed, and
    /// `None` for one of the text.
    pub(super) fn window_command(
        &mut self,
        command: Command,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        Some(match command {
            Command::CommandPalette => self.open_chooser(Kind::Commands, viewport, platform),
            Command::QuickOpen => self.open_chooser(Kind::Files, viewport, platform),
            Command::RecentFiles => self.open_chooser(Kind::Recent, viewport, platform),
            Command::SearchEverywhere => self.open_chooser(Kind::Everywhere, viewport, platform),
            Command::GoToLine => self.open_chooser(Kind::Line, viewport, platform),
            Command::Outline => self.open_outline(viewport, platform),
            Command::ChangeLanguage => self.open_languages(viewport, platform),
            Command::ChangeEncoding => self.open_encodings(viewport, platform),
            Command::ChangeLineEnding => self.open_line_endings(viewport, platform),
            Command::ChangeIndentation => self.open_indentations(viewport, platform),
            Command::Open => self.open_chosen(platform),
            Command::OpenFile => self.open_file(platform),
            Command::ToggleFileTree => self.toggle_tree(),
            Command::Quit => self.quit(platform),
            Command::Register => self.register(true, platform),
            Command::Unregister => self.register(false, platform),
            Command::ToggleIgnoredFiles => self.toggle_ignored(platform),
            Command::LargerFont | Command::SmallerFont => {
                let by = if command == Command::LargerFont {
                    1.0
                } else {
                    -1.0
                };
                let in_terminal = self.has_terminal_keys();
                self.change_settings(|settings| settings.larger_font(by, in_terminal), platform);
                false
            }
            Command::ResetFontSize => {
                let in_terminal = self.has_terminal_keys();
                self.change_settings(|settings| settings.usual_font(in_terminal), platform);
                false
            }
            Command::Settings => self.open_settings(platform),
            Command::OpenSettingsFile => self.open_settings_file(platform),
            Command::AddLanguage => self.add_language(platform),
            Command::AddFormatter => self.add_formatter(platform),
            // It is for the active text, also from the tree.
            Command::Format => self.format_active(platform),
            Command::About => self.open_about(platform),
            Command::Licenses => self.open_own(Own::Licenses),
            Command::WhatIsNew => self.open_own(Own::News),
            Command::CheckForUpdates => self.check_for_updates(platform),
            Command::InstallUpdate => self.install_update(platform),
            Command::CopyFacts => self.copy_facts(viewport.scale, platform),
            // It goes to the active file, also from the tree.
            Command::ToggleWrapping => {
                let island = self.active_island(viewport);
                self.forward_to(&island, &Event::Command(command), platform)
            }
            Command::SwitchPreview => self.switch_preview(viewport),
            Command::Save => {
                // The other files are saved at once.
                if self.has_typed_ahead() {
                    self.keep_for_text(&Event::Command(command));
                }
                self.save_by_hand(platform)
            }
            Command::SaveAs => {
                let has_tab = !self.tabs.is_empty();
                if has_tab {
                    self.save_as(self.tabs.active_index(), platform);
                }
                has_tab
            }
            Command::CloseTab => self.close_active(platform),
            Command::CloseOtherTabs => self.close_others(platform),
            Command::CloseAllTabs => self.close_all(platform),
            Command::CloseFolder => self.close_folder(platform),
            Command::ReopenClosedTab => self.reopen(platform),
            Command::NextTab => self.step(true),
            Command::PreviousTab => self.step(false),
            Command::SwitchTab => self.switch(false),
            Command::SwitchTabBack => self.switch(true),
            Command::OpenBeside => self.open_beside(),
            Command::MoveTab => self.move_active(),
            Command::OtherSide => self.go_to_other_side(),
            Command::FileHistory => self.show_history(earlier::Kind::Local, platform),
            Command::NextDifference => self.go_to_difference(true, viewport),
            Command::PreviousDifference => self.go_to_difference(false, viewport),
            Command::DeleteHistory => self.delete_history(platform),
            Command::NextChange => self.go_to_change(true, viewport),
            Command::PreviousChange => self.go_to_change(false, viewport),
            Command::RevertChange => self.revert_changes(),
            Command::CompareWithCommit => self.compare_with_commit(platform),
            Command::OpenChanged => self.open_changed_file(platform),
            Command::DiscardChanges => self.discard_chosen(platform),
            Command::ShowCommit => self.show_chosen_commit(),
            Command::Push => self.push(platform),
            Command::Pull => self.pull(platform),
            Command::Fetch => self.fetch(platform),
            // What goes on stands in the place of the branch.
            Command::Branches if self.name_of_what_goes_on().is_some() => {
                self.ask_to_stop(platform)
            }
            Command::Branches if self.needs_trust() => self.ask_for_trust(platform),
            Command::Branches => self.open_branches(Purpose::Switch, viewport, platform),
            Command::NewBranch => self.open_branches(Purpose::Create, viewport, platform),
            Command::MergeBranch => self.open_branches(Purpose::Merge, viewport, platform),
            Command::RenameBranch => self.open_branches(Purpose::Rename, viewport, platform),
            Command::DeleteBranch => self.open_branches(Purpose::Delete, viewport, platform),
            Command::Clone => self.open_clone("", platform),
            Command::CreateRepository => self.create_repository(platform),
            Command::OpenOnServer => self.open_on_server(platform),
            Command::NewRequest => self.new_request(platform),
            Command::ShowRequests => self.show_requests(),
            Command::CheckOutRequest => self.check_out_at_keys(platform),
            Command::SignIn => {
                self.uses_git() && !self.is_signing_in() && self.ask_for_new_sign_in(Then::Told)
            }
            Command::Back => self.travel(false, viewport),
            Command::Forward => self.travel(true, viewport),
            Command::NewFile => self.begin_new(Naming::NewFile, viewport, platform),
            Command::NewFolder => self.begin_new(Naming::NewFolder, viewport, platform),
            Command::Rename => self.begin_rename(viewport, platform),
            Command::MoveToTrash => self.trash_chosen(viewport, platform),
            _ => return None,
        })
    }
}
