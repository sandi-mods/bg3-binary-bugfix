//! The functions that led to a place in the code.

use crate::win::{read, Context, RtlLookupFunctionEntry, RtlVirtualUnwind};

/// Passes each address on the call stack to `visit`, the current one first, until it returns false or
/// the stack ends. Does not allocate.
///
/// # Safety
/// `context` must be that of a thread that does not run in the meantime, or of the caller.
pub unsafe fn walk(mut context: Context, mut visit: impl FnMut(u64) -> bool) {
    let mut address = context.get(Context::RIP);
    // A call to a bad address has that as its first address, and the caller after it.
    while visit(address) {
        let stack = context.get(Context::RSP);
        let Some(top_of_stack) = read::<u64>(stack as usize) else { return };
        let mut image_base = 0;
        let function = RtlLookupFunctionEntry(address, &mut image_base, std::ptr::null_mut());
        if function.is_null() {
            context.set(Context::RIP, top_of_stack);
            context.set(Context::RSP, stack + 8);
        } else {
            let mut handler_data = std::ptr::null_mut();
            let mut establisher = 0;
            RtlVirtualUnwind(
                0,
                image_base,
                address,
                function,
                &mut context,
                &mut handler_data,
                &mut establisher,
                std::ptr::null_mut(),
            );
        }
        address = context.get(Context::RIP);
        if address == 0 {
            return;
        }
    }
}
