//! 上傳完把閒置記憶體還給系統。
//!
//! 讀取用量時會產生大量小物件，全部釋放後 glibc 仍把空出來的堆積區留給程式重用，
//! 來源端每次上傳之間大多在等待，這些空間就一直算在容器名下（實測約 150 MB）。
//! `malloc_trim(0)` 把每個 arena 中整頁空著的記憶體還給核心，不影響使用中的資料。

/// 只在 Linux（glibc）有作用；其他平台不做事。
pub fn release_free_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim 只整理 glibc 自己的空閒區塊，任何時候都可以呼叫。
    unsafe {
        libc::malloc_trim(0);
    }
}
