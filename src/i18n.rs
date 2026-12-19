//! Compile-time bilingual strings for the panel, Win32 shell and workers.
//! One RLPaste process owns one active store and one application language.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::{
    Globalization::GetUserDefaultUILanguage, System::SystemServices::LANG_CHINESE,
};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "zh-CN")]
    Chinese,
    #[default]
    #[serde(rename = "system", other)]
    System,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

impl Language {
    fn use_english(self, lang_id: u16) -> bool {
        match self {
            Self::English => true,
            Self::Chinese => false,
            // The low ten bits of a Windows LANGID identify the primary language.
            Self::System => u32::from(lang_id & 0x03ff) != LANG_CHINESE,
        }
    }

    pub fn activate(self) {
        let english = self.use_english(unsafe { GetUserDefaultUILanguage() });
        ENGLISH.store(english, Ordering::Relaxed);
    }
}

#[inline]
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

#[inline]
pub fn pick(zh: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { zh }
}

// Each key must supply both translations. A call returns a borrowed literal,
// without allocation, locks or a string lookup during rendering.
macro_rules! strings {
    ($($key:ident: $zh:literal => $en:literal,)+) => {
        $(
            #[inline]
            pub fn $key() -> &'static str {
                pick($zh, $en)
            }
        )+
        #[cfg(test)]
        const CATALOG: &[(&str, &str, &str)] = &[$((stringify!($key), $zh, $en)),+];
    };
}

strings! {
    // Navigation and the history panel
    demo_title: "RLPaste · 演示" => "RLPaste · Demo",
    preview_title: "内容预览" => "Clip preview",
    edit: "编辑内容" => "Edit",
    settings: "设置" => "Settings",
    storage: "数据与迁移" => "Data and migration",
    shortcuts: "快捷键" => "Keyboard shortcuts",
    ignored_apps: "忽略的应用" => "Ignored apps",
    back_hint: "返回  Esc" => "Back  Esc",
    prev_hint: "上一条  ↑" => "Previous clip  ↑",
    next_hint: "下一条  ↓" => "Next clip  ↓",
    undo_hint: "撤销  Ctrl + Z" => "Undo  Ctrl + Z",
    redo_hint: "重做  Ctrl + Y" => "Redo  Ctrl + Y",
    help_hint: "快捷键  F1" => "Keyboard shortcuts  F1",
    close_hint: "关闭  Esc" => "Close  Esc",
    undo: "撤销" => "Undo",
    search_clipboard: "搜索剪贴板" => "Search clipboard",
    clear_search: "清除搜索" => "Clear search",
    resume_hint: "已暂停，点击继续记录" => "Recording paused. Click to resume.",
    filter_hint: "筛选记录  Tab" => "Filter clips  Tab",
    unpin_hint: "取消固定  Ctrl + P" => "Unpin window  Ctrl + P",
    pin_hint: "固定窗口  Ctrl + P" => "Pin window  Ctrl + P",
    settings_hint: "设置  Ctrl + ," => "Settings  Ctrl + ,",
    path_only: "仅路径" => "Path only",
    unfavorite: "取消收藏" => "Unfavorite",
    favorite_hint: "收藏  Ctrl + D" => "Favorite  Ctrl + D",
    preview_hint: "预览  Space" => "Preview  Space",
    copy_hint: "仅复制  Ctrl + C" => "Copy only  Ctrl + C",
    more: "更多操作" => "More actions",
    no_results: "没有匹配的内容" => "No matches",
    paused: "已暂停记录" => "Recording paused",
    empty_history: "复制的内容会出现在这里" => "Items you copy will appear here",
    no_stars: "还没有收藏" => "No favorites yet",
    no_clips: "暂无记录" => "No clips here",
    resume: "继续记录" => "Resume recording",
    all: "全部" => "All clips",
    favorites: "收藏" => "Favorites",
    texts: "文本" => "Text",
    links: "链接" => "Links",
    images: "图片" => "Images",
    videos: "视频" => "Videos",
    files: "文件" => "Files",
    just_now: "刚刚" => "Just now",

    // Actions, editor and preview
    preview: "预览" => "Preview",
    edit_plain: "编辑为纯文本" => "Edit as plain text",
    open_link: "打开链接" => "Open link",
    open_editor: "用文本编辑器打开" => "Open in text editor",
    pick_to_open: "选择文件打开…" => "Choose a file…",
    open_default: "用默认应用打开" => "Open in default app",
    open_with: "打开方式…" => "Open with…",
    show_in_folder: "在文件夹中显示" => "Show in folder",
    copy_only: "仅复制" => "Copy only",
    paste_path: "粘贴路径" => "Paste path",
    paste_plain: "以纯文本粘贴" => "Paste as plain text",
    favorite: "收藏" => "Favorite",
    ignore_app: "忽略此应用" => "Ignore this app",
    delete_clip: "删除记录" => "Delete clip",
    choose_file: "选择文件" => "Choose a file",
    cancel: "取消" => "Cancel",
    discard_question: "放弃修改？" => "Discard changes?",
    discard_explanation: "本次编辑还没有保存，原记录会保留。" => "Your changes are unsaved. The original clip will stay in your history.",
    discard: "放弃修改" => "Discard",
    clear_question: "清空未收藏记录？" => "Clear all except favorites?",
    clear: "清空" => "Clear",
    ignore_question: "忽略此应用？" => "Ignore this app?",
    ignore: "忽略" => "Ignore",
    export_title: "导出本地备份" => "Export local backup",
    choose_location: "选择位置" => "Choose location",
    merge_title: "合并本地备份" => "Merge local backup",
    merge_explanation: "仅从可信备份导入历史和收藏，保留当前设置。重复记录会自动合并。" => "Only import backups you trust. This merges clips and favorites, skips duplicates and keeps your current settings.",
    choose_backup: "选择备份" => "Choose backup",
    open_in_app: "此记录可用系统应用打开" => "Open this clip in its default app.",
    enter_text: "请输入内容" => "Enter some text.",
    saved: "已保存修改" => "Changes saved",
    saved_copy: "已另存为新记录" => "Saved as a new clip",
    insert_limit: "无法插入 · 文本上限为 128 KB，不能含空字符" => "Use up to 128 KB of text without null characters.",
    plain_copy_notice: "另存纯文本，保留原记录" => "Saves a plain-text copy",
    save_copy: "另存为新记录" => "Save as new",
    save_paste: "保存并粘贴" => "Save and paste",
    saving: "保存中…" => "Saving…",
    save_text: "另存为文本" => "Save as text",
    save: "保存" => "Save",
    date_pattern: "%m 月 %d 日  %H:%M" => "%b %d, %H:%M",
    edit_hint: "编辑内容  Ctrl + E" => "Edit  Ctrl + E",
    open_hint: "用系统应用打开  Ctrl + O" => "Open in default app  Ctrl + O",
    truncated: "预览已截断，粘贴仍保留完整内容" => "Preview shortened. Pasting keeps the full clip.",
    archived: "已保存文件副本" => "Files archived",
    paths_only: "仅保存路径，粘贴需要原文件" => "Only paths saved. Pasting requires the original files.",
    loading: "正在读取…" => "Loading…",
    delete_hint: "删除  Delete" => "Delete clip  Del",
    plain: "纯文本粘贴" => "Paste as plain text",
    copy: "复制" => "Copy",
    paste: "粘贴" => "Paste",
    pause_video: "暂停预览" => "Pause preview",
    play_video: "静音预览" => "Play muted",

    // Preferences and shortcuts
    listener_warning: "剪贴板监听不可用，请重启应用" => "Restart RLPaste to resume clipboard monitoring.",
    hotkey_warning: "Win + V 未能接管，可从托盘打开" => "Win + V unavailable. Open from the system tray.",
    fallback_warning: "Ctrl + Alt + V 已被其他应用占用" => "Another app is using Ctrl + Alt + V.",
    tray_warning: "托盘图标不可用，可重新运行程序打开" => "Tray icon unavailable. Run RLPaste again to open it.",
    language: "语言" => "Language",
    theme: "外观" => "Appearance",
    dark: "深色" => "Dark",
    light: "浅色" => "Light",
    system: "跟随系统" => "System",
    single_click: "单击记录" => "Single click",
    close_on_paste: "粘贴后自动关闭" => "Close after pasting",
    win_v: "用 Win + V 打开" => "Open with Win + V",
    start_at_login: "登录 Windows 时启动" => "Start with Windows",
    near_pointer: "在鼠标附近打开" => "Open near the pointer",
    default_plain: "默认以纯文本粘贴" => "Paste as plain text by default",
    animations: "过渡动画" => "Animations",
    quit: "退出程序" => "Quit",
    record: "记录剪贴板" => "Record clipboard history",
    clip_limit: "未收藏上限" => "Clip limit",
    file_limit: "单条文件副本" => "Archive per clip",
    limit_info: "目录、云端占位文件和超限文件仅保存路径。写入时会清理超出条数或 2 GB 的最早未收藏记录。" => "Only paths are saved for folders, cloud placeholders and large files. New clips replace the oldest ones at the clip limit or 2 GB. Favorites stay.",
    export: "导出备份" => "Export backup",
    merge: "合并备份" => "Merge backup",
    data_folder: "打开数据目录" => "Open data folder",
    clear_others: "清空未收藏记录" => "Clear all except favorites",
    privacy: "数据库和备份为本地明文，请妥善保管。" => "History and backups are unencrypted. Keep them private.",
    navigation: "唤起与查找" => "Navigation",
    toggle: "显示或隐藏" => "Show or hide",
    alternate: "备用快捷键" => "Alternate shortcut",
    search: "搜索" => "Search",
    type_to_search: "直接输入 / Ctrl + F" => "Start typing / Ctrl + F",
    cycle: "切换分类" => "Switch filters",
    select_clip: "选择记录" => "Select a clip",
    preview_back: "预览或返回" => "Preview or go back",
    clear_or_back: "清除搜索或返回" => "Clear search or go back",
    clip_actions: "处理内容" => "Clip actions",
    paste_selected: "粘贴所选记录" => "Paste selected clip",
    plain_or_paths: "纯文本或文件路径" => "Paste plain text or paths",
    edit_text: "编辑文本或链接" => "Edit text or link",
    open_app: "用系统应用打开" => "Open in default app",
    choose_app: "选择打开方式" => "Choose an app",
    save_or_paste: "保存编辑或保存并粘贴" => "Save or save and paste",
    quick_paste: "快速粘贴第 1 至 9 条" => "Paste clip 1–9",
    toggle_favorite: "收藏或取消收藏" => "Toggle favorite",
    undo_delete: "撤销删除" => "Undo deletion",
    right_click: "右键 / Shift + F10" => "Right-click / Shift + F10",
    window: "窗口" => "Window",
    pin: "固定窗口" => "Pin window",
    ignore_tip: "右键任意记录，选择“忽略此应用”即可添加来源。移除后只会记录新复制的内容。" => "Right-click a clip and choose “Ignore this app” to add its source here. Removing an app resumes recording for new clips only.",
    remove: "移除" => "Remove",

    // Status messages
    resumed: "已恢复记录" => "Recording resumed",
    no_plain: "此记录没有纯文本" => "This clip has no plain text.",
    demo_startup: "演示模式不会修改系统启动项" => "Demo mode leaves startup settings unchanged.",
    ignored: "已排除此来源，历史记录保留" => "App ignored. Existing clips kept.",
    restart_listener: "监听未启动，请重新打开 RLPaste" => "Restart RLPaste to start recording clips.",
    use_fallback: "Win + V 不可用，可按 Ctrl + Alt + V" => "Win + V unavailable. Press Ctrl + Alt + V instead.",
    use_tray: "快捷键不可用，可从托盘打开" => "Shortcuts unavailable. Open RLPaste from the tray.",
    demo_external: "演示模式不会启动外部应用" => "Demo mode keeps external apps closed.",
    demo_clipboard: "演示模式不会改动系统剪贴板" => "Demo mode leaves your clipboard unchanged.",
    copied: "已复制到剪贴板" => "Copied to clipboard",

    // Windows shell, backup dialogs and startup
    instance_lock: "无法创建实例锁" => "Could not create the instance lock.",
    older_instance: "另一个版本的 RLPaste 仍在运行或暂时没有响应。\n\n请右键任务栏托盘中的 RLPaste 图标，选择「退出 RLPaste」，然后点击「重试」。" => "Another version of RLPaste is running or has stopped responding.\n\nRight-click the RLPaste tray icon, choose Quit RLPaste, then click Retry.",
    upgrade: "启动新版 RLPaste" => "Start the new version of RLPaste",
    pause: "暂停记录" => "Pause recording",
    recording: "正在记录" => "Recording",
    listener_down: "监听不可用" => "Recording unavailable",
    click_open: "单击打开" => "Click to open",
    open_history: "打开剪贴板" => "Open clipboard history",
    quit_tray: "退出 RLPaste" => "Quit RLPaste",
    shortcut_service: "无法启动快捷键服务" => "Could not start the shortcut service.",
    register_window: "无法注册消息窗口" => "Could not register the message window.",
    service_window: "RLPaste 服务" => "RLPaste service",
    message_window: "无法创建消息窗口" => "Could not create the message window.",
    startup_error: "RLPaste 启动失败" => "RLPaste could not start.",
    window_error: "无法创建窗口" => "Could not create the window.",
    missing_folder: "缺少数据目录" => "Specify a data folder after --data-dir.",
    unknown_arg: "未知选项" => "Unknown option",
    app_folder: "找不到程序目录" => "Could not find the application folder.",
    local_folder: "找不到本地数据目录" => "Could not find the local data folder.",
    export_filter: "RLPaste 备份 (*.rlpaste)\0*.rlpaste\0\0" => "RLPaste backup (*.rlpaste)\0*.rlpaste\0\0",
    import_filter: "RLPaste 备份 (*.rlpaste;*.sqlite3)\0*.rlpaste;*.sqlite3\0\0" => "RLPaste backup (*.rlpaste;*.sqlite3)\0*.rlpaste;*.sqlite3\0\0",
    export_dialog: "导出剪贴板备份" => "Export clipboard backup",
    merge_dialog: "合并 RLPaste 备份" => "Merge RLPaste backup",
    picker_unavailable: "无法打开文件选择器" => "Could not open the file picker.",
    path_too_long: "文件路径过长" => "The file path is too long.",
    choose_first: "请先选择一个文件" => "Choose a file first.",
    read_path: "无法读取文件路径" => "Could not read the file path.",
    missing_local: "找不到本地文件" => "Local file not found.",
    open_with_failed: "无法显示 Windows 打开方式" => "Could not show the Windows “Open with” dialog.",
    locate_failed: "无法定位文件" => "Could not locate the file.",
    reveal_failed: "无法在文件夹中显示" => "Could not show the file in its folder.",
    open_failed: "打开失败" => "Could not open item",
    no_folder: "找不到数据目录" => "Data folder not found.",
    folder_failed: "无法打开目录" => "Could not open the folder.",

    // Clipboard and paste notifications
    register_formats: "无法注册剪贴板格式" => "Could not register clipboard formats.",
    large_text: "文本超出 8 MB 限制" => "Text exceeds the 8 MB limit.",
    nothing_to_copy: "没有可复制的内容" => "Nothing to copy.",
    cancelled: "已取消粘贴" => "Paste canceled.",
    new_copy: "已复制了新内容，未覆盖剪贴板" => "A newer copy is on the clipboard. It was left intact.",
    busy: "剪贴板正忙" => "The clipboard is busy.",
    changed: "剪贴板内容已被替换" => "The clipboard contents changed.",
    explorer: "资源管理器" => "File Explorer",
    notepad: "记事本" => "Notepad",
    snipping: "截图工具" => "Snipping Tool",
    wechat: "微信" => "WeChat",
    terminal: "终端" => "Terminal",
    paint: "画图" => "Paint",
    open_clipboard: "无法打开剪贴板，请稍后重试" => "Could not open the clipboard. Try again shortly.",
    too_large: "内容太大，已跳过这次复制" => "Skipped a clip that was too large.",
    read_clipboard: "无法读取剪贴板数据" => "Could not read the clipboard.",
    read_list: "无法读取文件列表" => "Could not read the file list.",
    invalid_path: "文件路径无效" => "Invalid file path.",
    incomplete_list: "文件列表不完整" => "The file list is incomplete.",
    invalid_encoding: "文件路径编码无效" => "Invalid file path encoding.",
    bad_path: "无效路径" => "Invalid path.",
    out_of_memory: "内存不足" => "Out of memory.",
    allocate: "无法分配剪贴板数据" => "Could not allocate clipboard memory.",
    write_format: "格式写入失败" => "Could not write the clipboard format.",
    no_target: "未识别到输入窗口。内容已复制，请在输入框按 Ctrl + V。" => "No input window found. Copied to the clipboard. Press Ctrl + V where you want to paste.",
    target_closed: "原窗口已关闭或最小化。内容已复制。" => "The original window closed or was minimized. Your clip was copied.",
    switched: "当前窗口已切换。为避免粘贴到其他应用，已仅复制。" => "You switched windows. The clip was copied without pasting.",
    foreground: "未能切回原窗口。请在原输入框按 Ctrl + V。" => "Could not return to the original window. Press Ctrl + V in the original field.",
    focus: "原输入框未恢复焦点。内容已复制，请点击输入框后按 Ctrl + V。" => "The original field lost focus. Your clip was copied. Click the field and press Ctrl + V.",
    keys_held: "快捷键仍被按住。请松开按键后按 Ctrl + V。" => "The shortcut is still pressed. Release the keys, then press Ctrl + V.",
    replaced: "剪贴板已被其他内容替换，已取消粘贴。请重新选择记录。" => "The clipboard changed. Paste canceled. Select the clip again.",
    clipboard_in_use: "其他应用正在使用剪贴板，请稍后重试。" => "Another app is using the clipboard. Try again shortly.",
    rejected: "Windows 未接受粘贴请求。请在目标窗口按 Ctrl + V。" => "Windows declined the paste request. Press Ctrl + V in the target window.",
    readonly: "输入框只读或已禁用。内容已复制。" => "This field is read-only or disabled. Your clip was copied.",
    delivery_timeout: "输入框没有及时响应，请先检查内容是否已粘贴。" => "The field took too long to respond. Check whether the clip was pasted before trying again.",

    // Images and video
    image_large: "图像过大" => "Image too large.",
    bad_dib: "无效的 DIB" => "Invalid DIB image.",
    bitmap_failure: "无法生成位图" => "Could not create a bitmap.",
    no_cover: "无视频封面" => "No video thumbnail available.",
    bad_thumbnail: "缩略图尺寸无效" => "Invalid thumbnail size.",
    bad_stream: "无效的视频流" => "Invalid video stream.",
    frame_error: "无法读取视频帧" => "Could not read the video frame.",
    local_only: "仅本地文件可预览" => "Only local files can be previewed.",
    no_folder_preview: "无法预览文件夹" => "Folders cannot be previewed.",

    // Database, editing and opening files
    open_store: "无法打开历史数据库" => "Could not open the history database.",
    write_busy: "写入繁忙，已跳过一次复制" => "Storage busy. One clip was skipped.",
    search_failed: "检索失败" => "Search failed",
    no_video: "视频不可用" => "Video unavailable.",
    no_db: "数据库不可用" => "Database unavailable.",
    no_service: "剪贴板服务不可用" => "Clipboard service unavailable.",
    exported: "备份已导出" => "Backup exported",
    history: "历史记录" => "History",
    action_failed: "操作失败" => "Operation failed",
    not_backup: "不是 RLPaste 备份" => "This file is not an RLPaste backup.",
    foreign_db: "数据库属于另一个程序" => "This database belongs to a different app.",
    short_read: "读取文件不完整" => "The file could not be read in full.",
    file_changed: "文件在保存期间被改动" => "The file changed while it was being saved.",
    clip_limit_error: "剪贴板内容超出大小限制" => "Clipboard contents exceed the size limit.",
    cannot_edit: "记录已不存在或不支持编辑" => "This clip is missing or cannot be edited.",
    no_text: "没有可编辑的文本" => "No editable text.",
    edit_limit: "超过 128 KB，请用系统应用打开完整文本" => "Over 128 KB. Open in an external editor to see the full text.",
    bad_text: "文本过大或含空字符" => "The text is too large or contains a null character.",
    edit_conflict: "原记录已更改，请重新打开" => "The original clip changed. Reopen it to edit.",
    must_copy: "此记录含有其他格式，请另存为文本" => "This clip has other formats. Save it as a plain-text copy.",
    duplicate: "已有相同记录，请修改内容后再保存" => "This clip already exists. Change the text before saving.",
    error_link: "此链接无效，已取消打开" => "Could not open this invalid link.",
    long_link: "链接过长" => "The link is too long.",
    missing_clip: "这条记录已不存在" => "This clip no longer exists.",
    unknown_kind: "未知内容类型" => "Unknown content type.",
    missing_file: "没有这个文件" => "File not found.",
    original_missing: "找不到本地原件，请检查路径或使用“粘贴路径”" => "Original file missing. Check its location or use “Paste path”.",
    folder_direct: "文件夹请直接打开" => "Open folders directly.",
    unsupported_file: "此文件类型不直接打开，请在文件夹中显示" => "Use “Show in folder” for this file type.",
    no_files: "这条记录没有文件" => "This clip contains no files.",
    no_open_text: "没有可打开的文本" => "No text to open.",
    source_image: "无法读取原始图片" => "Could not read the original image.",
    nothing_to_open: "没有可打开的内容" => "Nothing to open.",
    open_dir: "外部打开目录不可用" => "The folder for external copies is unavailable.",
    copy_error: "无法建立新的文件副本" => "Could not create a new file copy.",
    incomplete_file: "文件副本不完整" => "The archived file is incomplete.",
    not_video: "不是视频" => "This clip is not a video.",
    path_saved: "仅保存了原文件路径" => "Only the original path was saved.",
    bad_video: "视频格式无效" => "Invalid video format.",
    bad_name: "无效的文件名" => "Invalid file name.",
    bad_restore: "恢复目录无效" => "Invalid restore folder.",
    no_restore_path: "找不到可用的恢复路径" => "No available path for the restored file.",
    plain_missing: "这条记录没有纯文本" => "No plain text in this clip.",
    file_path_only: "找不到原文件，仅保存了路径" => "Original file missing. Only its path was saved.",
    backup_path: "备份路径无效" => "Invalid backup path.",
    choose_other: "请选择其他备份文件" => "Choose a different backup file.",
    overwrite_db: "不能覆盖正在使用的数据库" => "Cannot overwrite the active database.",
    verify_error: "备份校验失败" => "Backup verification failed.",
    missing_backup: "备份不存在" => "Backup not found.",
    merge_self: "不能合并当前数据库" => "Cannot merge the active database into itself.",
    corrupt_backup: "备份损坏" => "The backup is damaged.",
    bad_schema: "备份表结构无效" => "Invalid backup schema.",
    incomplete_backup: "备份中有不完整的内容" => "The backup contains incomplete clips.",
    bad_file_info: "备份文件信息无效" => "Invalid file metadata in the backup.",
}

pub fn count(n: usize, singular: &str, plural: &str) -> String {
    format!("{n} {}", if n == 1 { singular } else { plural })
}

pub fn characters(n: usize) -> String {
    if english() {
        count(n, "character", "characters")
    } else {
        format!("{n} 字")
    }
}

pub fn deleted(n: usize) -> String {
    if english() {
        format!("Deleted {}", count(n, "clip", "clips"))
    } else {
        format!("已删除 {n} 条记录")
    }
}

pub fn imported(n: usize) -> String {
    if english() {
        format!("Merged {}", count(n, "new clip", "new clips"))
    } else {
        format!("已合并 {n} 条新记录")
    }
}

pub fn copies(n: usize) -> String {
    if !english() {
        format!("复制 {n} 次")
    } else if n == 1 {
        "Copied once".to_owned()
    } else {
        format!("Copied {n} times")
    }
}

pub fn local_data(n: usize, size: String) -> String {
    if english() {
        format!(
            "Local data   ·   {}   ·   {size}",
            count(n, "clip", "clips")
        )
    } else {
        format!("本地数据   ·   {n} 条   ·   {size}")
    }
}

pub fn clear_summary(clips: usize, stars: usize) -> String {
    if english() {
        format!(
            "Delete {} and keep {}? This leaves the Windows clipboard unchanged.",
            count(clips, "clip", "clips"),
            count(stars, "favorite", "favorites")
        )
    } else {
        format!("将删除 {clips} 条记录，保留 {stars} 条收藏。此操作不会清除 Windows 系统剪贴板。")
    }
}

pub fn ignore_summary(source: String) -> String {
    if english() {
        format!("Stop recording new clips from {source}? Existing clips will stay in your history.")
    } else {
        format!("以后将跳过来自 {source} 的复制内容。已经保存的记录会保留。")
    }
}

pub fn export_summary(clips: usize, paths: usize) -> String {
    if english() {
        format!(
            "Save {} and archived files. {} will be saved by path only. Store this unencrypted backup somewhere safe.",
            count(clips, "clip", "clips"),
            count(paths, "file", "files")
        )
    } else {
        format!(
            "将保存 {clips} 条记录和已归档的附件。{paths} 个文件只包含路径。备份未加密，请存放在可信位置。"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_windows_language_and_respects_explicit_choice() {
        for id in [0x0804, 0x0404, 0x0c04, 0x1004, 0x1404, 0x7804] {
            assert!(!Language::System.use_english(id));
            assert!(Language::English.use_english(id));
        }
        for id in [0x0409, 0x0809, 0x0411, 0x040c, 0] {
            assert!(Language::System.use_english(id));
            assert!(!Language::Chinese.use_english(id));
        }
    }

    #[test]
    fn every_message_has_both_languages() {
        for &(key, zh, en) in CATALOG {
            assert!(!zh.trim().is_empty() && !en.trim().is_empty(), "{key}");
            assert!(
                !en.chars().any(|ch| ('\u{3400}'..='\u{9fff}').contains(&ch)),
                "{key}"
            );
            assert_eq!(zh.matches('\0').count(), en.matches('\0').count(), "{key}");
        }
        assert_eq!(count(1, "clip", "clips"), "1 clip");
        assert_eq!(count(0, "clip", "clips"), "0 clips");
    }
}
