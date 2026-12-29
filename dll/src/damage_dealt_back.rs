//! Damage dealt back to an attacker is not an attack, and is not critical because the attack was.
//!
//! An effect that deals damage starts from a copy of the hit that set it off. When a passive or status
//! answers an attack with damage, that is the attacker's own hit. The damage then counted as an attack,
//! which let bonuses such as Hex apply, and an attacker's critical hit doubled the dice against them.
//! Now the copy that the damage is made from loses both. The hit itself is unchanged, for the conditions
//! of the effect and for the effects after it.

use crate::detour::{call_target, only_match, Detour};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// `esv::functor::StatsFunctorDealDamage::Execute`: copies the hit that the damage is made from.
const COPY_SITE: &str = "48 8D 95 A0 07 00 00 48 8D 8D 60 05 00 00 E8 ?? ?? ?? ?? 90 44 8B B5 ?? ?? ?? ?? \
    44 89 B5 ?? ?? ?? ?? 80 BD ?? ?? ?? ?? 0A 75 23";
const COPY_CALL: usize = 14;
/// `mov [rbp],r9; mov r15,r8; mov [rbp+98h],r8` near the start of the function, which keeps its parameters.
const KEEP_BEFORE: usize = 0x603;
const KEEP_CODE: [u8; 14] = [0x4C, 0x89, 0x4D, 0, 0x4D, 0x8B, 0xF8, 0x4C, 0x89, 0x85, 0x98, 0, 0, 0];
/// `mov r8,[rbp+98h]; mov r9,[rbp]`: who deals the damage, and who takes it.
const PASS_DEALER_AND_TARGET: [u8; 11] = [0x4C, 0x8B, 0x85, 0x98, 0, 0, 0, 0x4C, 0x8B, 0x4D, 0];

/// Offsets in `eoc::HitDesc`.
const EFFECT_FLAGS: usize = 0x2C;
const INFLICTER: usize = 0x30;
const INFLICTER_OWNER: usize = 0x38;
const ATTACK_TYPE: usize = 0x4F;

const CRITICAL: u32 = 8;
const NO_ATTACK: u8 = 0;

/// For the log.
pub static HAS_CHANGED: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct EntityRef {
    entity: u64,
    world: usize,
}

type CopyHit = unsafe extern "system" fn(copy: *mut u8, hit: *const u8) -> *mut c_void;
static COPY_HIT: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn copy_hit(
    copy: *mut u8,
    hit: *const u8,
    dealer: *const EntityRef,
    target: *const EntityRef,
) -> *mut c_void {
    let original: CopyHit = std::mem::transmute(COPY_HIT.load(Ordering::Acquire));
    let result = original(copy, hit);
    if is_dealt_back(copy, (*dealer).entity, (*target).entity) {
        *copy.add(EFFECT_FLAGS).cast::<u32>() &= !CRITICAL;
        *copy.add(ATTACK_TYPE) = NO_ATTACK;
        HAS_CHANGED.store(true, Ordering::Relaxed);
    }
    result
}

/// Whether the one who takes the damage made the hit, and the one who deals it did not.
unsafe fn is_dealt_back(hit: *const u8, dealer: u64, target: u64) -> bool {
    let made_by = [INFLICTER, INFLICTER_OWNER].map(|offset| hit.add(offset).cast::<u64>().read());
    made_by.contains(&target) && !made_by.contains(&dealer)
}

pub struct Hook {
    detour: Detour,
}

impl Hook {
    /// None, with nothing patched, unless the code is what we read.
    ///
    /// # Safety
    /// As for `Detour::redirect_call`.
    pub unsafe fn install(image: *mut u8, length: usize) -> Option<Self> {
        let call = image.add(find(std::slice::from_raw_parts(image, length))? + COPY_CALL);
        COPY_HIT.store(call_target(call)?, Ordering::Release);
        let detour = Detour::redirect_call(call, &PASS_DEALER_AND_TARGET, copy_hit as *const () as usize)?;
        Some(Self { detour })
    }

    pub fn address(&self) -> usize {
        self.detour.address()
    }

    pub fn remove(&self) {
        self.detour.remove();
    }
}

fn find(code: &[u8]) -> Option<usize> {
    let site = only_match(code, COPY_SITE)?;
    code.get(site.checked_sub(KEEP_BEFORE)?..)?.starts_with(&KEEP_CODE).then_some(site)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_exe::{GameExe, Rva};
    use crate::win;

    const ATTACKER: u64 = 1;
    const DEFENDER: u64 = 2;
    const WEAPON: u64 = 3;
    const BYSTANDER: u64 = 4;
    const HIT: u32 = 1;
    const MELEE_WEAPON_ATTACK: u8 = 2;
    const HIT_SIZE: usize = 0x1C0;

    unsafe extern "system" fn copy_bytes(copy: *mut u8, hit: *const u8) -> *mut c_void {
        std::ptr::copy_nonoverlapping(hit, copy, HIT_SIZE);
        copy.cast()
    }

    fn critical_hit(inflicter: u64, owner: u64) -> Vec<u8> {
        let mut hit = vec![0; HIT_SIZE];
        hit[EFFECT_FLAGS..EFFECT_FLAGS + 4].copy_from_slice(&(HIT | CRITICAL).to_le_bytes());
        hit[INFLICTER..INFLICTER + 8].copy_from_slice(&inflicter.to_le_bytes());
        hit[INFLICTER_OWNER..INFLICTER_OWNER + 8].copy_from_slice(&owner.to_le_bytes());
        hit[ATTACK_TYPE] = MELEE_WEAPON_ATTACK;
        hit
    }

    /// Calls the hook as the game does, with the dealer and the target in the frame at rbp.
    unsafe fn caller() -> unsafe extern "system" fn(*mut u8, *const u8, *const usize) {
        // push rbp; sub rsp,20h; mov rbp,r8
        let mut code = vec![0x55, 0x48, 0x83, 0xEC, 0x20, 0x49, 0x8B, 0xE8];
        code.extend(PASS_DEALER_AND_TARGET);
        code.extend([0x48, 0xB8]); // mov rax,copy_hit
        code.extend((copy_hit as *const () as u64).to_le_bytes());
        code.extend([0xFF, 0xD0, 0x48, 0x83, 0xC4, 0x20, 0x5D, 0xC3]); // call rax; add rsp,20h; pop rbp; ret
        std::mem::transmute(win::executable_copy(&code).unwrap())
    }

    #[test]
    fn only_damage_dealt_back_to_the_attacker_stops_being_a_critical_attack() {
        COPY_HIT.store(copy_bytes as *const () as usize, Ordering::Release);
        let call = unsafe { caller() };
        let damage = |hit: Vec<u8>, dealer: u64, target: u64| {
            let (dealer, target) = (EntityRef { entity: dealer, world: 0 }, EntityRef { entity: target, world: 0 });
            let mut frame = [0usize; 0x14];
            frame[0] = &target as *const EntityRef as usize;
            frame[0x98 / 8] = &dealer as *const EntityRef as usize;
            let (before, mut copy) = (hit.clone(), vec![0; HIT_SIZE]);
            unsafe { call(copy.as_mut_ptr(), hit.as_ptr(), frame.as_ptr()) };
            assert_eq!(hit, before, "the hit itself");
            let flags = u32::from_le_bytes(copy[EFFECT_FLAGS..EFFECT_FLAGS + 4].try_into().unwrap());
            (flags, copy[ATTACK_TYPE])
        };
        let attack = (HIT | CRITICAL, MELEE_WEAPON_ATTACK);
        let no_attack = (HIT, NO_ATTACK);

        assert_eq!(damage(critical_hit(ATTACKER, ATTACKER), DEFENDER, ATTACKER), no_attack, "dealt back");
        assert_eq!(damage(critical_hit(WEAPON, ATTACKER), DEFENDER, ATTACKER), no_attack, "to a thrower");
        assert_eq!(damage(critical_hit(ATTACKER, ATTACKER), ATTACKER, DEFENDER), attack, "extra damage");
        assert_eq!(damage(critical_hit(WEAPON, ATTACKER), ATTACKER, DEFENDER), attack, "extra damage of a throw");
        assert_eq!(damage(critical_hit(ATTACKER, ATTACKER), ATTACKER, ATTACKER), attack, "to oneself");
        assert_eq!(damage(critical_hit(ATTACKER, ATTACKER), ATTACKER, BYSTANDER), attack, "to someone else");
        assert_eq!(damage(critical_hit(0, 0), DEFENDER, ATTACKER), attack, "a hit without an attacker");
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_code_in_the_game_exe_is_the_code_we_read() {
        let game = GameExe::open();
        let site = Rva { dx11: 0x36ea609, vulkan: 0x36ea539 };
        assert_eq!(game.only_match(COPY_SITE), game.offset(site));
        assert!(find(&game.image()).is_some());
    }
}
