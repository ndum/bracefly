//! What a program tells `VoiceOver` and others through AppKit.

use super::*;

/// What a part of a window is, and what kind of it.
pub(crate) type NSAccessibilityRole = NSString;
pub(crate) type NSAccessibilitySubrole = NSString;
/// What happened to a part.
pub(crate) type NSAccessibilityNotificationName = NSString;

numbers! {
    NSAccessibilityPriorityLevel(NSInteger) {
        Medium = 50,
    }
}

#[cfg_attr(target_os = "macos", link(name = "AppKit", kind = "framework"))]
unsafe extern "C-unwind" {
    pub(crate) safe static NSAccessibilityAnnouncementKey: &'static NSString;
    pub(crate) safe static NSAccessibilityPriorityKey: &'static NSString;

    pub(crate) safe static NSAccessibilityButtonRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityCheckBoxRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityGroupRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityHeadingRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityImageRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityIncrementorRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityLinkRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityListRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityMenuButtonRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityOutlineRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityPopUpButtonRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityRadioButtonRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityRadioGroupRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityRowRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityStaticTextRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityTabGroupRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityTextAreaRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityTextFieldRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityToolbarRole: &'static NSAccessibilityRole;
    pub(crate) safe static NSAccessibilityUnknownRole: &'static NSAccessibilityRole;

    pub(crate) safe static NSAccessibilityOutlineRowSubrole: &'static NSAccessibilitySubrole;
    pub(crate) safe static NSAccessibilitySecureTextFieldSubrole: &'static NSAccessibilitySubrole;
    pub(crate) safe static NSAccessibilitySwitchSubrole: &'static NSAccessibilitySubrole;
    pub(crate) safe static NSAccessibilityTabButtonSubrole: &'static NSAccessibilitySubrole;
    pub(crate) safe static NSAccessibilityToggleSubrole: &'static NSAccessibilitySubrole;

    pub(crate) safe static NSAccessibilityAnnouncementRequestedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilityFocusedUIElementChangedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilityLayoutChangedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilityRowCollapsedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilityRowCountChangedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilityRowExpandedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilitySelectedChildrenChangedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilitySelectedRowsChangedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilitySelectedTextChangedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilityTitleChangedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilityUIElementDestroyedNotification:
        &'static NSAccessibilityNotificationName;
    pub(crate) safe static NSAccessibilityValueChangedNotification:
        &'static NSAccessibilityNotificationName;

    /// The object is a part of a window, or a window.
    pub(crate) fn NSAccessibilityPostNotification(
        element: &AnyObject,
        name: &NSAccessibilityNotificationName,
    );
    /// The object is a part of a window, or a window, and the values belong to their keys.
    pub(crate) fn NSAccessibilityPostNotificationWithUserInfo(
        element: &AnyObject,
        name: &NSAccessibilityNotificationName,
        info: Option<&NSDictionary<NSString, AnyObject>>,
    );
    /// The part around `element` that macOS shows to others. The answer is only shown.
    pub(crate) fn NSAccessibilityUnignoredAncestor(element: &AnyObject) -> *mut AnyObject;
}

classes! {
    /// A part of a window that is no view.
    NSAccessibilityElement: NSObject {}
}
