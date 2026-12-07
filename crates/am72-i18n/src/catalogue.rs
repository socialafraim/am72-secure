//! The string catalogue. Keys are grouped by surface; the player's nine status
//! messages come straight from PLAYBACK_PASSWORD_SPEC.md §4.

/// A translatable string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    AppTitle,
    PlayerMachineIdLabel,
    PlayerCopyMachineId,
    PlayerInstruction,
    PlayerPasswordLabel,
    PlayerUnlock,
    PlayerRemember,
    TokenIncomplete,
    TokenNewerVersion,
    TokenInvalid,
    TokenWrongDevice,
    TokenWrongPackage,
    TokenExpired,
    TokenPlaysUsed,
    TokenDeviceUnusable,
    PackageDamaged,
    InternalNotImplemented,
    RuntimeUnavailable,
}

impl Key {
    pub const ALL: [Key; 18] = [
        Key::AppTitle,
        Key::PlayerMachineIdLabel,
        Key::PlayerCopyMachineId,
        Key::PlayerInstruction,
        Key::PlayerPasswordLabel,
        Key::PlayerUnlock,
        Key::PlayerRemember,
        Key::TokenIncomplete,
        Key::TokenNewerVersion,
        Key::TokenInvalid,
        Key::TokenWrongDevice,
        Key::TokenWrongPackage,
        Key::TokenExpired,
        Key::TokenPlaysUsed,
        Key::TokenDeviceUnusable,
        Key::PackageDamaged,
        Key::InternalNotImplemented,
        Key::RuntimeUnavailable,
    ];
}

use crate::Lang;

/// Look up a string. Total: every key has both languages, enforced by a test.
pub fn t(lang: Lang, key: Key) -> &'static str {
    match (key, lang) {
        (Key::AppTitle, Lang::Ar) => "AM72 Secure",
        (Key::AppTitle, Lang::En) => "AM72 Secure",

        (Key::PlayerMachineIdLabel, Lang::Ar) => "معرّف الجهاز",
        (Key::PlayerMachineIdLabel, Lang::En) => "Machine ID",

        (Key::PlayerCopyMachineId, Lang::Ar) => "نسخ المعرّف",
        (Key::PlayerCopyMachineId, Lang::En) => "Copy Machine ID",

        (Key::PlayerInstruction, Lang::Ar) => "ابعت المعرّف ده للمالك، وهو هيبعتلك الباسورد.",
        (Key::PlayerInstruction, Lang::En) => {
            "Send this ID to the owner; they will send you the password."
        }

        (Key::PlayerPasswordLabel, Lang::Ar) => "باسورد التشغيل",
        (Key::PlayerPasswordLabel, Lang::En) => "Playback Password",

        (Key::PlayerUnlock, Lang::Ar) => "فتح",
        (Key::PlayerUnlock, Lang::En) => "Unlock",

        (Key::PlayerRemember, Lang::Ar) => "تذكر باسورد التشغيل على الجهاز ده",
        (Key::PlayerRemember, Lang::En) => "Remember the playback password on this device",

        (Key::TokenIncomplete, Lang::Ar) => "الباسورد ناقص. انسخه تاني.",
        (Key::TokenIncomplete, Lang::En) => "This password is incomplete. Copy it again.",

        (Key::TokenNewerVersion, Lang::Ar) => "الباسورد ده من إصدار أحدث من البرنامج.",
        (Key::TokenNewerVersion, Lang::En) => {
            "This password was made by a newer version of the player."
        }

        (Key::TokenInvalid, Lang::Ar) => "الباسورد ده غير صحيح.",
        (Key::TokenInvalid, Lang::En) => "This password is not valid.",

        (Key::TokenWrongDevice, Lang::Ar) => {
            "الباسورد ده اتعمل لجهاز تاني. ابعت معرّف الجهاز للمالك."
        }
        (Key::TokenWrongDevice, Lang::En) => {
            "This password was issued for a different device. Send this Machine ID to the owner."
        }

        (Key::TokenWrongPackage, Lang::Ar) => "الباسورد ده لملف تاني.",
        (Key::TokenWrongPackage, Lang::En) => "This password belongs to a different package.",

        (Key::TokenExpired, Lang::Ar) => "الباسورد انتهت صلاحيته. اطلب واحد جديد.",
        (Key::TokenExpired, Lang::En) => "This password has expired. Ask the owner for a new one.",

        (Key::TokenPlaysUsed, Lang::Ar) => "عدد مرات التشغيل خلص.",
        (Key::TokenPlaysUsed, Lang::En) => "The allowed number of plays is used up.",

        (Key::TokenDeviceUnusable, Lang::Ar) => "الباسورد مش شغال على الجهاز ده.",
        (Key::TokenDeviceUnusable, Lang::En) => "This password cannot be used on this device.",

        (Key::PackageDamaged, Lang::Ar) => "الملف فيه تلف.",
        (Key::PackageDamaged, Lang::En) => "The package is damaged.",

        (Key::InternalNotImplemented, Lang::Ar) => "الحاجة دي لسه مش متاحة في النسخة دي.",
        (Key::InternalNotImplemented, Lang::En) => "This feature is not available in this build.",

        (Key::RuntimeUnavailable, Lang::Ar) => "تعذّر تجهيز مشغّل المستندات على الجهاز ده.",
        (Key::RuntimeUnavailable, Lang::En) => {
            "The document engine could not be prepared on this machine."
        }
    }
}
