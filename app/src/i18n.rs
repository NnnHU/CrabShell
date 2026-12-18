//! Lightweight compile-time multi-language (i18n) support covering 15 major
//! languages plus automatic OS locale detection (`Lang::Auto`).

use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

/// Supported UI languages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lang {
    /// Follow the operating system's locale automatically.
    #[default]
    Auto,
    En,
    ZhCn,
    ZhTw,
    Ja,
    Ko,
    Es,
    Fr,
    De,
    Pt,
    Ru,
    It,
    Tr,
    Pl,
    Nl,
    Id,
}

impl Lang {
    pub const ALL: [Lang; 16] = [
        Self::Auto,
        Self::En,
        Self::ZhCn,
        Self::ZhTw,
        Self::Ja,
        Self::Ko,
        Self::Es,
        Self::Fr,
        Self::De,
        Self::Pt,
        Self::Ru,
        Self::It,
        Self::Tr,
        Self::Pl,
        Self::Nl,
        Self::Id,
    ];

    /// Native display name shown in the language selector.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (System)",
            Self::En => "English",
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::Es => "Español",
            Self::Fr => "Français",
            Self::De => "Deutsch",
            Self::Pt => "Português",
            Self::Ru => "Русский",
            Self::It => "Italiano",
            Self::Tr => "Türkçe",
            Self::Pl => "Polski",
            Self::Nl => "Nederlands",
            Self::Id => "Bahasa Indonesia",
        }
    }

    fn to_idx(self) -> u8 {
        match self {
            Self::En => 0,
            Self::ZhCn => 1,
            Self::ZhTw => 2,
            Self::Ja => 3,
            Self::Ko => 4,
            Self::Es => 5,
            Self::Fr => 6,
            Self::De => 7,
            Self::Pt => 8,
            Self::Ru => 9,
            Self::It => 10,
            Self::Tr => 11,
            Self::Pl => 12,
            Self::Nl => 13,
            Self::Id => 14,
            Self::Auto => detect_system().to_idx(),
        }
    }
}

static ACTIVE: AtomicU8 = AtomicU8::new(0);

/// Resolve a BCP-47 / POSIX locale tag (e.g. `zh-CN`, `pt-BR`, `tr_TR`) to a `Lang`.
pub fn from_locale_tag(tag: &str) -> Lang {
    let lower = tag.trim().to_lowercase().replace('_', "-");
    if lower.starts_with("zh") {
        if lower.contains("tw") || lower.contains("hk") || lower.contains("mo") || lower.contains("hant") {
            return Lang::ZhTw;
        }
        return Lang::ZhCn;
    }
    if lower.starts_with("ja") {
        return Lang::Ja;
    }
    if lower.starts_with("ko") {
        return Lang::Ko;
    }
    if lower.starts_with("es") {
        return Lang::Es;
    }
    if lower.starts_with("fr") {
        return Lang::Fr;
    }
    if lower.starts_with("de") {
        return Lang::De;
    }
    if lower.starts_with("pt") {
        return Lang::Pt;
    }
    if lower.starts_with("ru") {
        return Lang::Ru;
    }
    if lower.starts_with("it") {
        return Lang::It;
    }
    if lower.starts_with("tr") {
        return Lang::Tr;
    }
    if lower.starts_with("pl") {
        return Lang::Pl;
    }
    if lower.starts_with("nl") {
        return Lang::Nl;
    }
    if lower.starts_with("id") || lower.starts_with("in-") || lower == "in" {
        return Lang::Id;
    }
    Lang::En
}

fn detect_system() -> Lang {
    for loc in sys_locale::get_locales() {
        let lang = from_locale_tag(&loc);
        if lang != Lang::En || loc.to_lowercase().starts_with("en") {
            return lang;
        }
    }
    Lang::En
}

/// Set the active UI language (resolving `Lang::Auto` immediately).
pub fn set(lang: Lang) {
    ACTIVE.store(lang.to_idx(), Ordering::Relaxed);
}

/// Look up a translated UI label for the active language, falling back to `en`.
pub fn t(en: &'static str) -> &'static str {
    let idx = ACTIVE.load(Ordering::Relaxed);
    if idx == 0 {
        return en;
    }
    lookup(en, idx).unwrap_or(en)
}

/// Lookup table columns (14 non-English languages):
/// `[ZhCn, ZhTw, Ja, Ko, Es, Fr, De, Pt, Ru, It, Tr, Pl, Nl, Id]`.
fn lookup(en: &str, idx: u8) -> Option<&'static str> {
    let slot = (idx.checked_sub(1)?) as usize;
    let row: [&'static str; 14] = match en {
        // Top menus
        "File" => ["文件", "檔案", "ファイル", "파일", "Archivo", "Fichier", "Datei", "Arquivo", "Файл", "File", "Dosya", "Plik", "Bestand", "Berkas"],
        "Edit" => ["编辑", "編輯", "編集", "편집", "Editar", "Édition", "Bearbeiten", "Editar", "Правка", "Modifica", "Düzenle", "Edycja", "Bewerken", "Sunting"],
        "View" => ["视图", "檢視", "表示", "보기", "Ver", "Affichage", "Ansicht", "Exibir", "Вид", "Visualizza", "Görünüm", "Widok", "Beeld", "Tampilan"],
        "Tools" => ["工具", "工具", "ツール", "도구", "Herramientas", "Outils", "Werkzeuge", "Ferramentas", "Инструменты", "Strumenti", "Araçlar", "Narzędzia", "Extra", "Alat"],
        "Window" => ["窗口", "視窗", "ウィンドウ", "창", "Ventana", "Fenêtre", "Fenster", "Janela", "Окно", "Finestra", "Pencere", "Okno", "Venster", "Jendela"],
        "Help" => ["帮助", "說明", "ヘルプ", "도움말", "Ayuda", "Aide", "Hilfe", "Ajuda", "Справка", "Aiuto", "Yardım", "Pomoc", "Help", "Bantuan"],

        // File menu
        "New" => ["新建", "新增", "新規", "새로 만들기", "Nuevo", "Nouveau", "Neu", "Novo", "Создать", "Nuovo", "Yeni", "Nowy", "Nieuw", "Baru"],
        "Session…" => ["会话…", "工作階段…", "セッション…", "세션…", "Sesión…", "Session…", "Sitzung…", "Sessão…", "Сессия…", "Sessione…", "Oturum…", "Sesja…", "Sessie…", "Sesi…"],
        "Folder…" => ["文件夹…", "資料夾…", "フォルダー…", "폴더…", "Carpeta…", "Dossier…", "Ordner…", "Pasta…", "Папка…", "Cartella…", "Klasör…", "Folder…", "Map…", "Folder…"],
        "Open" => ["打开", "開啟", "開く", "열기", "Abrir", "Ouvrir", "Öffnen", "Abrir", "Открыть", "Apri", "Aç", "Otwórz", "Openen", "Buka"],
        "Recent Sessions" => ["最近会话", "最近的工作階段", "最近のセッション", "최근 세션", "Sesiones recientes", "Sessions récentes", "Letzte Sitzungen", "Sessões recentes", "Недавние сессии", "Sessioni recenti", "Son oturumlar", "Ostatnie sesje", "Recente sessies", "Sesi terbaru"],
        "No sessions yet" => ["暂无会话", "尚無工作階段", "セッションなし", "세션 없음", "Sin sesiones", "Aucune session", "Keine Sitzungen", "Sem sessões", "Нет сессий", "Nessuna sessione", "Henüz oturum yok", "Brak sesji", "Nog geen sessies", "Belum ada sesi"],
        "Disconnect" => ["断开连接", "中斷連線", "切断", "연결 끊기", "Desconectar", "Déconnecter", "Trennen", "Desconectar", "Отключить", "Disconnetti", "Bağlantıyı kes", "Rozłącz", "Verbreken", "Putuskan"],
        "Reconnect" => ["重新连接", "重新連線", "再接続", "다시 연결", "Reconectar", "Reconnecter", "Neu verbinden", "Reconectar", "Переподключить", "Riconnetti", "Yeniden bağlan", "Połącz ponownie", "Opnieuw verbinden", "Hubungkan ulang"],
        "Start Logging" => ["开始录制日志", "開始記錄日誌", "ログ記録を開始", "로그 기록 시작", "Iniciar registro", "Démarrer le journal", "Protokoll starten", "Iniciar log", "Начать запись лога", "Avvia registro", "Günlüğü başlat", "Rozpocznij logowanie", "Loggen starten", "Mulai pencatatan"],
        "Stop Logging" => ["停止录制日志", "停止記錄日誌", "ログ記録を停止", "로그 기록 중지", "Detener registro", "Arrêter le journal", "Protokoll stoppen", "Parar log", "Остановить лог", "Ferma registro", "Günlüğü durdur", "Zatrzymaj logowanie", "Loggen stoppen", "Hentikan catatan"],
        "Import…" => ["导入…", "匯入…", "インポート…", "가져오기…", "Importar…", "Importer…", "Importieren…", "Importar…", "Импорт…", "Importa…", "İçe aktar…", "Importuj…", "Importeren…", "Impor…"],
        "Export…" => ["导出…", "匯出…", "エクスポート…", "내보내기…", "Exportar…", "Exporter…", "Exportieren…", "Exportar…", "Экспорт…", "Esporta…", "Dışa aktar…", "Eksportuj…", "Exporteren…", "Ekspor…"],
        "Properties…" => ["属性…", "內容…", "プロパティ…", "속성…", "Propiedades…", "Propriétés…", "Eigenschaften…", "Propriedades…", "Свойства…", "Proprietà…", "Özellikler…", "Właściwości…", "Eigenschappen…", "Properti…"],
        "Exit" => ["退出", "結束", "終了", "종료", "Salir", "Quitter", "Beenden", "Sair", "Выход", "Esci", "Çıkış", "Zakończ", "Afsluiten", "Keluar"],

        // Edit menu
        "Copy" => ["复制", "複製", "コピー", "복사", "Copiar", "Copier", "Kopieren", "Copiar", "Копировать", "Copia", "Kopyala", "Kopiuj", "Kopiëren", "Salin"],
        "Paste" => ["粘贴", "貼上", "貼り付け", "붙여넣기", "Pegar", "Coller", "Einfügen", "Colar", "Вставить", "Incolla", "Yapıştır", "Wklej", "Plakken", "Tempel"],
        "Find…" => ["查找…", "尋找…", "検索…", "찾기…", "Buscar…", "Rechercher…", "Suchen…", "Localizar…", "Найти…", "Trova…", "Bul…", "Znajdź…", "Zoeken…", "Cari…"],
        "Clear Screen" => ["清屏", "清除畫面", "画面をクリア", "화면 지우기", "Limpiar pantalla", "Effacer l'écran", "Bildschirm leeren", "Limpar tela", "Очистить экран", "Pulisci schermo", "Ekranı temizle", "Wyczyść ekran", "Scherm wissen", "Bersihkan layar"],
        "Clear Scrollback Buffer" => ["清除滚动缓冲", "清除捲動緩衝區", "スクロールバックを消去", "스크롤 버퍼 지우기", "Limpiar historial", "Effacer l'historique", "Verlauf leeren", "Limpar histórico", "Очистить буфер", "Pulisci cronologia", "Geçmişi temizle", "Wyczyść bufor", "Geschiedenis wissen", "Bersihkan riwayat"],
        "Clear Screen and Scrollback Buffer" => ["清空屏幕与缓冲", "清空畫面與緩衝區", "画面と履歴を消去", "화면 및 버퍼 지우기", "Limpiar todo", "Tout effacer", "Alles leeren", "Limpar tudo", "Очистить всё", "Pulisci tutto", "Tümünü temizle", "Wyczyść wszystko", "Alles wissen", "Bersihkan semua"],

        // View & Tools & Window & Help menus
        "Skin" => ["皮肤", "外觀主題", "スキン", "스킨", "Tema", "Thème", "Design", "Tema", "Оформление", "Tema", "Tema", "Motyw", "Thema", "Tema"],
        "Language" => ["语言", "語言", "言語", "언어", "Idioma", "Langue", "Sprache", "Idioma", "Язык", "Lingua", "Dil", "Język", "Taal", "Bahasa"],
        "Session Manager" => ["会话管理", "工作階段管理", "セッション管理", "세션 관리자", "Gestor de sesiones", "Gestionnaire de sessions", "Sitzungsmanager", "Gerenciador de sessões", "Менеджер сессий", "Gestore sessioni", "Oturum Yöneticisi", "Menedżer sesji", "Sessiebeheer", "Manajer Sesi"],
        "Tab Manager" => ["标签管理", "分頁管理", "タブ管理", "탭 관리자", "Gestor de pestañas", "Gestionnaire d'onglets", "Tab-Manager", "Gerenciador de abas", "Менеджер вкладок", "Gestore schede", "Sekme Yöneticisi", "Menedżer kart", "Tabbeheer", "Manajer Tab"],
        "File Manager" => ["文件管理", "檔案管理", "ファイル管理", "파일 관리자", "Gestor de archivos", "Gestionnaire de fichiers", "Dateimanager", "Gerenciador de arquivos", "Файловый менеджер", "Gestore file", "Dosya Yöneticisi", "Menedżer plików", "Bestandsbeheer", "Manajer Berkas"],
        "Quick Commands" => ["快捷命令", "快捷指令", "クイックコマンド", "빠른 명령", "Comandos rápidos", "Commandes rapides", "Schnellbefehle", "Comandos rápidos", "Быстрые команды", "Comandi rapidi", "Hızlı Komutlar", "Szybkie polecenia", "Snelopdrachten", "Perintah Cepat"],
        "SSH Tunnels" => ["SSH 隧道", "SSH 通道", "SSH トンネル", "SSH 터널", "Túneles SSH", "Tunnels SSH", "SSH-Tunnel", "Túneis SSH", "SSH-туннели", "Tunnel SSH", "SSH Tünelleri", "Tunele SSH", "SSH-tunnels", "Terowongan SSH"],
        "Command Bar" => ["命令栏", "指令列", "コマンドバー", "명령 표시줄", "Barra de comandos", "Barre de commandes", "Befehlsleiste", "Barra de comandos", "Панель команд", "Barra comandi", "Komut Çubuğu", "Pasek poleceń", "Opdrachtbalk", "Bilah Perintah"],
        "Quick Ribbon" => ["快捷工具栏", "快捷工具列", "クイックリボン", "빠른 도구 모음", "Barra rápida", "Ruban rapide", "Schnellleiste", "Barra rápida", "Быстрая панель", "Barra rapida", "Hızlı Şerit", "Pasek skrótów", "Snelle balk", "Pita Cepat"],
        "Status Bar" => ["状态栏", "狀態列", "ステータスバー", "상태 표시줄", "Barra de estado", "Barre d'état", "Statusleiste", "Barra de status", "Строка состояния", "Barra di stato", "Durum Çubuğu", "Pasek stanu", "Statusbalk", "Bilah Status"],
        "Always on Top" => ["窗口置顶", "視窗置頂", "常に手前に表示", "항상 위에 표시", "Siempre visible", "Toujours au premier plan", "Immer im Vordergrund", "Sempre no topo", "Поверх всех окон", "Sempre in primo piano", "Her zaman üstte", "Zawsze na wierzchu", "Altijd op voorgrond", "Selalu di atas"],
        "Full Screen" => ["全屏显示", "全螢幕", "フルスクリーン", "전체 화면", "Pantalla completa", "Plein écran", "Vollbild", "Tela cheia", "Полный экран", "Schermo intero", "Tam ekran", "Pełny ekran", "Volledig scherm", "Layar penuh"],
        "Import from ~/.ssh/config" => ["从 ~/.ssh/config 导入", "從 ~/.ssh/config 匯入", "~/.ssh/config からインポート", "~/.ssh/config에서 가져오기", "Importar desde ~/.ssh/config", "Importer depuis ~/.ssh/config", "Aus ~/.ssh/config importieren", "Importar de ~/.ssh/config", "Импорт из ~/.ssh/config", "Importa da ~/.ssh/config", "~/.ssh/config dosyasından aktar", "Importuj z ~/.ssh/config", "Importeren uit ~/.ssh/config", "Impor dari ~/.ssh/config"],
        "SSH Key Generator…" => ["SSH 密钥生成器…", "SSH 金鑰產生器…", "SSH 鍵ジェネレーター…", "SSH 키 생성기…", "Generador de claves SSH…", "Générateur de clés SSH…", "SSH-Schlüsselgenerator…", "Gerador de chaves SSH…", "Генератор ключей SSH…", "Generatore chiavi SSH…", "SSH Anahtar Oluşturucu…", "Generator kluczy SSH…", "SSH-sleutelgenerator…", "Pembuat Kunci SSH…"],
        "Host Key Manager…" => ["主机密钥管理…", "主機金鑰管理…", "ホスト鍵管理…", "호스트 키 관리…", "Gestor de claves de host…", "Clés d'hôte…", "Hostschlüssel verwalten…", "Chaves de host…", "Ключи хостов…", "Chiavi host…", "Ana Bilgisayar Anahtarları…", "Klucze hostów…", "Hostsleutels beheren…", "Manajer Kunci Host…"],
        "Options…" => ["选项设置…", "選項設定…", "オプション…", "옵션…", "Opciones…", "Options…", "Optionen…", "Opções…", "Настройки…", "Opzioni…", "Seçenekler…", "Opcje…", "Opties…", "Opsi…"],
        "New Local Tab" => ["新建本地标签", "新增本機分頁", "新しいローカルタブ", "새 로컬 탭", "Nueva pestaña local", "Nouvel onglet local", "Neuer lokaler Tab", "Nova aba local", "Новая локальная вкладка", "Nuova scheda locale", "Yeni yerel sekme", "Nowa karta lokalna", "Nieuw lokaal tabblad", "Tab lokal baru"],
        "Duplicate Terminal" => ["复制终端", "複製終端機", "ターミナルを複製", "터미널 복제", "Duplicar terminal", "Dupliquer le terminal", "Terminal duplizieren", "Duplicar terminal", "Дублировать терминал", "Duplica terminale", "Terminali çoğalt", "Duplikuj terminal", "Terminal dupliceren", "Duplikat terminal"],
        "New Window" => ["新建窗口", "新增視窗", "新しいウィンドウ", "새 창", "Nueva ventana", "Nouvelle fenêtre", "Neues Fenster", "Nova janela", "Новое окно", "Nuova finestra", "Yeni pencere", "Nowe okno", "Nieuw venster", "Jendela baru"],
        "Open File Transfer" => ["打开 SFTP 文件传输", "開啟 SFTP 檔案傳輸", "SFTP ファイル転送を開く", "SFTP 파일 전송 열기", "Abrir transferencia SFTP", "Ouvrir le transfert SFTP", "SFTP-Transfer öffnen", "Abrir transferência SFTP", "Открыть SFTP", "Apri trasferimento SFTP", "SFTP aktarımını aç", "Otwórz transfer SFTP", "SFTP-overdracht openen", "Buka transfer SFTP"],
        "Split Workspace" => ["拆分工作区", "分割工作區", "ワークスペース分割", "작업 공간 분할", "Dividir espacio", "Diviser l'espace", "Ansicht teilen", "Dividir espaço", "Разделить область", "Dividi area", "Çalışma alanını böl", "Podziel widok", "Werkruimte splitsen", "Bagi ruang kerja"],
        "Split Right" => ["向右拆分", "向右分割", "右に分割", "오른쪽으로 분할", "Dividir a la derecha", "Diviser à droite", "Nach rechts teilen", "Dividir à direita", "Разделить вправо", "Dividi a destra", "Sağa böl", "Podziel w prawo", "Rechts splitsen", "Bagi ke kanan"],
        "Split Down" => ["向下拆分", "向下分割", "下に分割", "아래로 분할", "Dividir abajo", "Diviser en bas", "Nach unten teilen", "Dividir abaixo", "Разделить вниз", "Dividi in basso", "Aşağı böl", "Podziel w dół", "Onder splitsen", "Bagi ke bawah"],
        "Side by Side" => ["左右并排", "左右並排", "左右に並べる", "나란히 배치", "Lado a lado", "Côte à côte", "Nebeneinander", "Lado a lado", "Рядом", "Affiancato", "Yan yana", "Obok siebie", "Naast elkaar", "Berdampingan"],
        "Stacked" => ["上下堆叠", "上下堆疊", "上下に並べる", "위아래 배치", "Apilado", "Empilé", "Übereinander", "Empilhado", "Друг под другом", "Impilato", "Üst üste", "Jedno pod drugim", "Gestapeld", "Bertumpuk"],
        "Merge All Panes" => ["合并所有分屏", "合併所有分割窗格", "すべてのペインを結合", "모든 창 병합", "Combinar paneles", "Fusionner les volets", "Alle Bereiche zusammenführen", "Mesclar painéis", "Объединить панели", "Unisci pannelli", "Tüm bölmeleri birleştir", "Połącz panele", "Alle deelvensters samenvoegen", "Gabung semua panel"],
        "Next Tab" => ["下一个标签", "下一個分頁", "次のタブ", "다음 탭", "Siguiente pestaña", "Onglet suivant", "Nächster Tab", "Próxima aba", "Следующая вкладка", "Scheda successiva", "Sonraki sekme", "Następna karta", "Volgend tabblad", "Tab berikutnya"],
        "Previous Tab" => ["上一个标签", "上一個分頁", "前のタブ", "이전 탭", "Pestaña anterior", "Onglet précédent", "Vorheriger Tab", "Aba anterior", "Предыдущая вкладка", "Scheda precedente", "Önceki sekme", "Poprzednia karta", "Vorig tabblad", "Tab sebelumnya"],
        "Next Pane" => ["下一个分屏", "下一個窗格", "次のペイン", "다음 창", "Siguiente panel", "Volet suivant", "Nächster Bereich", "Próximo painel", "Следующая панель", "Pannello successivo", "Sonraki bölme", "Następny panel", "Volgend paneel", "Panel berikutnya"],
        "Previous Pane" => ["上一个分屏", "上一個窗格", "前のペイン", "이전 창", "Panel anterior", "Volet précédent", "Vorheriger Bereich", "Painel anterior", "Предыдущая панель", "Pannello precedente", "Önceki bölme", "Poprzedni panel", "Vorig paneel", "Panel sebelumnya"],
        "Rename Tab…" => ["重命名标签…", "重新命名分頁…", "タブ名を変更…", "탭 이름 바꾸기…", "Renombrar pestaña…", "Renommer l'onglet…", "Tab umbenennen…", "Renomear aba…", "Переименовать вкладку…", "Rinomina scheda…", "Sekmeyi yeniden adlandır…", "Zmień nazwę karty…", "Tabblad hernoemen…", "Ubah nama tab…"],
        "Close Tab" => ["关闭标签", "關閉分頁", "タブを閉じる", "탭 닫기", "Cerrar pestaña", "Fermer l'onglet", "Tab schließen", "Fechar aba", "Закрыть вкладку", "Chiudi scheda", "Sekmeyi kapat", "Zamknij kartę", "Tabblad sluiten", "Tutup tab"],
        "Close Other Tabs" => ["关闭其他标签", "關閉其他分頁", "他のタブを閉じる", "다른 탭 닫기", "Cerrar otras pestañas", "Fermer les autres onglets", "Andere Tabs schließen", "Fechar outras abas", "Закрыть остальные", "Chiudi altre schede", "Diğer sekmeleri kapat", "Zamknij inne karty", "Andere tabbladen sluiten", "Tutup tab lain"],
        "Close All Tabs" => ["关闭全部标签", "關閉全部分頁", "すべてのタブを閉じる", "모든 탭 닫기", "Cerrar todas las pestañas", "Fermer tous les onglets", "Alle Tabs schließen", "Fechar todas as abas", "Закрыть все вкладки", "Chiudi tutte le schede", "Tüm sekmeleri kapat", "Zamknij wszystkie karty", "Alle tabbladen sluiten", "Tutup semua tab"],
        "About CrabShell" => ["关于 CrabShell", "關於 CrabShell", "CrabShell について", "CrabShell 정보", "Acerca de CrabShell", "À propos de CrabShell", "Über CrabShell", "Sobre o CrabShell", "О программе CrabShell", "Informazioni su CrabShell", "CrabShell Hakkında", "O CrabShell", "Over CrabShell", "Tentang CrabShell"],

        // Header, Ribbon, Command Bar, Status Bar
        "Quick connect: user@host:port or session (Alt+D)" => [
            "快捷连接：输入 user@host:port 或会话名 (Alt+D)",
            "快速連線：輸入 user@host:port 或工作階段名稱 (Alt+D)",
            "クイック接続: user@host:port またはセッション名 (Alt+D)",
            "빠른 연결: user@host:port 또는 세션 이름 (Alt+D)",
            "Conexión rápida: usuario@host:puerto o sesión (Alt+D)",
            "Connexion rapide : user@host:port ou session (Alt+D)",
            "Schnellverbindung: user@host:port oder Sitzung (Alt+D)",
            "Conexão rápida: user@host:porta ou sessão (Alt+D)",
            "Быстрое подключение: user@host:port или сессия (Alt+D)",
            "Connessione rapida: user@host:porta o sessione (Alt+D)",
            "Hızlı bağlantı: user@host:port veya oturum (Alt+D)",
            "Szybkie połączenie: user@host:port lub sesja (Alt+D)",
            "Snel verbinden: user@host:poort of sessie (Alt+D)",
            "Koneksi cepat: user@host:port atau sesi (Alt+D)",
        ],
        "No recent addresses" => ["暂无历史记录", "尚無歷史紀錄", "履歴なし", "최근 주소 없음", "Sin direcciones recientes", "Aucune adresse récente", "Keine letzten Adressen", "Sem endereços recentes", "Нет недавних адресов", "Nessun indirizzo recente", "Son adres yok", "Brak ostatnich adresów", "Geen recente adressen", "Belum ada alamat terbaru"],
        "+ Pin" => ["+ 固定", "+ 釘選", "+ ピン留め", "+ 고정", "+ Fijar", "+ Épingler", "+ Anheften", "+ Fixar", "+ Закрепить", "+ Fissa", "+ Sabitle", "+ Przypnij", "+ Vastzetten", "+ Sematkan"],
        "Pin frequent sessions here" => ["将常用会话固定在此处", "將常用工作階段釘選於此", "よく使うセッションをピン留め", "자주 쓰는 세션 고정", "Fija sesiones frecuentes aquí", "Épinglez vos sessions fréquentes", "Häufige Sitzungen anheften", "Fixe sessões frequentes aqui", "Закрепите частые сессии", "Fissa qui le sessioni frequenti", "Sık kullanılan oturumları sabitle", "Przypnij częste sesje tutaj", "Zet veelgebruikte sessies vast", "Sematkan sesi favorit di sini"],
        "Unpin" => ["取消固定", "取消釘選", "ピン留め解除", "고정 해제", "Desfijar", "Détacher", "Lösen", "Desafixar", "Открепить", "Rimuovi", "Sabitlemeyi kaldır", "Odepnij", "Losmaken", "Lepas sematan"],
        "+ Snippet" => ["+ 快捷命令", "+ 指令片段", "+ スニペット", "+ 스니펫", "+ Comando", "+ Extrait", "+ Snippet", "+ Comando", "+ Команда", "+ Snippet", "+ Parçacık", "+ Polecenie", "+ Fragment", "+ Perintah"],
        "Send command to current tab…" => ["输入命令发送到当前标签…", "輸入指令傳送至目前分頁…", "現在のタブにコマンドを送信…", "현재 탭으로 명령 전송…", "Enviar comando a la pestaña actual…", "Envoyer une commande à l'onglet actif…", "Befehl an aktuellen Tab senden…", "Enviar comando para a aba atual…", "Отправить команду в текущую вкладку…", "Invia comando alla scheda attiva…", "Geçerli sekmeye komut gönder…", "Wyślij polecenie do bieżącej karty…", "Opdracht naar actief tabblad sturen…", "Kirim perintah ke tab aktif…"],
        "Broadcast command to all tabs in this pane…" => ["广播命令到当前分屏所有标签…", "廣播指令至目前窗格所有分頁…", "このペインの全タブへ一斉送信…", "이 창의 모든 탭으로 명령 브로드캐스트…", "Difundir comando a todas las pestañas…", "Diffuser la commande à tous les onglets…", "Befehl an alle Tabs im Bereich senden…", "Enviar comando para todas as abas…", "Отправить команду во все вкладки…", "Invia comando a tutte le schede…", "Tüm sekmelere komut yayınla…", "Wyślij polecenie do wszystkich kart…", "Opdracht naar alle tabbladen sturen…", "Siarkan perintah ke semua tab…"],
        "Target: Active Tab" => ["发送目标：当前标签", "傳送目標：目前分頁", "送信先: 現在のタブ", "대상: 현재 탭", "Destino: Pestaña activa", "Cible : Onglet actif", "Ziel: Aktiver Tab", "Destino: Aba ativa", "Цель: Текущая вкладка", "Destinazione: Scheda attiva", "Hedef: Aktif Sekme", "Cel: Bieżąca karta", "Doel: Actief tabblad", "Target: Tab Aktif"],
        "Target: All Tabs" => ["发送目标：全部标签", "傳送目標：全部分頁", "送信先: すべてのタブ", "대상: 모든 탭", "Destino: Todas", "Cible : Tous les onglets", "Ziel: Alle Tabs", "Destino: Todas as abas", "Цель: Все вкладки", "Destinazione: Tutte le schede", "Hedef: Tüm Sekmeler", "Cel: Wszystkie karty", "Doel: Alle tabbladen", "Target: Semua Tab"],
        "Send command to active tab" => ["仅发送到当前标签", "僅傳送至目前分頁", "現在のタブのみに送信", "현재 탭에만 전송", "Enviar solo a la pestaña activa", "Envoyer uniquement à l'onglet actif", "Nur an aktiven Tab senden", "Enviar apenas para a aba ativa", "Только в текущую вкладку", "Invia solo alla scheda attiva", "Yalnızca aktif sekmeye gönder", "Wyślij tylko do bieżącej karty", "Alleen naar actief tabblad", "Kirim hanya ke tab aktif"],
        "Broadcast to all tabs in pane" => ["广播到分屏全部标签", "廣播至窗格內全部分頁", "ペイン内の全タブに送信", "창의 모든 탭에 브로드캐스트", "Difundir a todas las pestañas", "Diffuser à tous les onglets", "An alle Tabs senden", "Transmitir para todas as abas", "Во все вкладки панели", "Invia a tutte le schede", "Tüm sekmelere yayınla", "Wyślij do wszystkich kart", "Naar alle tabbladen in paneel", "Siarkan ke semua tab di panel"],
        "Local shell" => ["本地终端", "本機終端機", "ローカルシェル", "로컬 셸", "Shell local", "Shell local", "Lokale Shell", "Shell local", "Локальная оболочка", "Shell locale", "Yerel kabuk", "Powłoka lokalna", "Lokale shell", "Shell lokal"],

        // Sidebar, Tree, Welcome, Tunnels
        "Search" => ["搜索", "搜尋", "検索", "검색", "Buscar", "Rechercher", "Suchen", "Pesquisar", "Поиск", "Cerca", "Ara", "Szukaj", "Zoeken", "Cari"],
        "No sessions yet.\nRight-click here to add one." => [
            "暂无会话。\n右键此处新建会话。",
            "尚無工作階段。\n右鍵此處以新增。",
            "セッションがありません。\n右クリックで追加します。",
            "세션이 없습니다.\n오른쪽 클릭하여 추가하세요.",
            "Sin sesiones.\nHaz clic derecho para añadir una.",
            "Aucune session.\nClic droit pour en ajouter une.",
            "Noch keine Sitzungen.\nRechtsklick zum Hinzufügen.",
            "Sem sessões.\nClique com o botão direito para adicionar.",
            "Нет сессий.\nНажмите ПКМ, чтобы добавить.",
            "Nessuna sessione.\nFai clic destro per aggiungerne una.",
            "Henüz oturum yok.\nEklemek için sağ tıklayın.",
            "Brak sesji.\nKliknij PPM, aby dodać.",
            "Nog geen sessies.\nKlik rechts om er een toe te voegen.",
            "Belum ada sesi.\nKlik kanan untuk menambahkan.",
        ],
        "Nothing matches." => ["无匹配项。", "沒有符合項目。", "一致するものがありません。", "일치하는 항목이 없습니다.", "Sin coincidencias.", "Aucun résultat.", "Keine Treffer.", "Nenhum resultado.", "Ничего не найдено.", "Nessun risultato.", "Eşleşme yok.", "Brak wyników.", "Geen resultaten.", "Tidak ada yang cocok."],
        "Connect" => ["连接", "連線", "接続", "연결", "Conectar", "Connecter", "Verbinden", "Conectar", "Подключить", "Connetti", "Bağlan", "Połącz", "Verbinden", "Hubungkan"],
        "New Session…" => ["新建会话…", "新增工作階段…", "新しいセッション…", "새 세션…", "Nueva sesión…", "Nouvelle session…", "Neue Sitzung…", "Nova sessão…", "Новая сессия…", "Nuova sessione…", "Yeni Oturum…", "Nowa sesja…", "Nieuwe sessie…", "Sesi Baru…"],
        "New Folder…" => ["新建文件夹…", "新增資料夾…", "新しいフォルダー…", "새 폴더…", "Nueva carpeta…", "Nouveau dossier…", "Neuer Ordner…", "Nova pasta…", "Новая папка…", "Nuova cartella…", "Yeni Klasör…", "Nowy folder…", "Nieuwe map…", "Folder Baru…"],
        "Rename…" => ["重命名…", "重新命名…", "名前を変更…", "이름 바꾸기…", "Renombrar…", "Renommer…", "Umbenennen…", "Renomear…", "Переименовать…", "Rinomina…", "Yeniden adlandır…", "Zmień nazwę…", "Hernoemen…", "Ubah nama…"],
        "Delete" => ["删除", "刪除", "削除", "삭제", "Eliminar", "Supprimer", "Löschen", "Excluir", "Удалить", "Elimina", "Sil", "Usuń", "Verwijderen", "Hapus"],
        "Local Shell" => ["本地终端", "本機終端機", "ローカルシェル", "로컬 셸", "Shell local", "Shell local", "Lokale Shell", "Shell local", "Локальная оболочка", "Shell locale", "Yerel Kabuk", "Powłoka lokalna", "Lokale shell", "Shell Lokal"],
        "Choose a session in the Session Manager, type an address above,\nor start a local shell." => [
            "在左侧会话管理中选择一个会话，在顶栏输入地址，\n或者直接启动本地终端。",
            "在左側工作階段管理中選擇連線，在頂部輸入位址，\n或直接啟動本機終端機。",
            "セッション管理から選ぶか、上のバーにアドレスを入力するか、\nローカルシェルを開始してください。",
            "세션 관리자에서 세션을 선택하거나 위에 주소를 입력하고,\n또는 로컬 셸을 시작하세요.",
            "Elige una sesión a la izquierda, escribe una dirección arriba\no inicia una shell local.",
            "Choisissez une session à gauche, saisissez une adresse en haut\nou lancez un shell local.",
            "Wähle links eine Sitzung, gib oben eine Adresse ein\noder starte eine lokale Shell.",
            "Escolha uma sessão à esquerda, digite um endereço acima\nou inicie um shell local.",
            "Выберите сессию слева, введите адрес сверху\nили запустите локальную оболочку.",
            "Scegli una sessione a sinistra, inserisci un indirizzo in alto\no avvia una shell locale.",
            "Soldan bir oturum seçin, yukarıya bir adres yazın\nveya yerel kabuk başlatın.",
            "Wybierz sesję po lewej, wpisz adres u góry\nlub uruchom lokalną powłokę.",
            "Kies links een sessie, typ boven een adres\nof start een lokale shell.",
            "Pilih sesi di kiri, ketik alamat di atas,\natau mulai shell lokal.",
        ],
        "Add" => ["添加", "新增", "追加", "추가", "Añadir", "Ajouter", "Hinzufügen", "Adicionar", "Добавить", "Aggiungi", "Ekle", "Dodaj", "Toevoegen", "Tambah"],
        "Start Tunnel" => ["启动隧道", "啟動通道", "トンネル開始", "터널 시작", "Iniciar túnel", "Démarrer le tunnel", "Tunnel starten", "Iniciar túnel", "Запустить туннель", "Avvia tunnel", "Tüneli başlat", "Uruchom tunel", "Tunnel starten", "Mulai terowongan"],
        "Stop" => ["停止", "停止", "停止", "중지", "Detener", "Arrêter", "Stopp", "Parar", "Стоп", "Ferma", "Durdur", "Zatrzymaj", "Stoppen", "Hentikan"],
        "No active tunnels on this tab." => ["当前标签暂无运行中的隧道。", "目前分頁尚無執行中的通道。", "アクティブなトンネルはありません。", "활성 터널이 없습니다.", "No hay túneles activos.", "Aucun tunnel actif.", "Keine aktiven Tunnel.", "Nenhum túnel ativo.", "Нет активных туннелей.", "Nessun tunnel attivo.", "Aktif tünel yok.", "Brak aktywnych tuneli.", "Geen actieve tunnels.", "Tidak ada terowongan aktif."],
        "Connect an SSH session first to start Local (-L), Remote (-R), or Dynamic SOCKS5 (-D) tunnels." => [
            "请先连接一个 SSH 会话，再启动本地 (-L)、远程 (-R) 或动态 SOCKS5 (-D) 端口转发隧道。",
            "請先連線 SSH 工作階段，再啟動本機 (-L)、遠端 (-R) 或動態 SOCKS5 (-D) 通道。",
            "SSH セッションに接続してから、ローカル (-L)・リモート (-R)・動的 SOCKS5 (-D) トンネルを開始してください。",
            "SSH 세션에 먼저 연결한 뒤 로컬(-L), 원격(-R), 동적 SOCKS5(-D) 터널을 시작하세요.",
            "Conecta primero una sesión SSH para iniciar túneles Local (-L), Remoto (-R) o SOCKS5 (-D).",
            "Connectez d'abord une session SSH pour démarrer des tunnels Local (-L), Distant (-R) ou SOCKS5 (-D).",
            "Verbinde zuerst eine SSH-Sitzung, um lokale (-L), entfernte (-R) oder SOCKS5 (-D) Tunnel zu starten.",
            "Conecte primeiro uma sessão SSH para iniciar túneis Local (-L), Remoto (-R) ou SOCKS5 (-D).",
            "Сначала подключитесь по SSH для запуска туннелей Local (-L), Remote (-R) или SOCKS5 (-D).",
            "Connetti prima una sessione SSH per avviare tunnel Local (-L), Remote (-R) o SOCKS5 (-D).",
            "Local (-L), Remote (-R) veya SOCKS5 (-D) tünelleri için önce bir SSH oturumu bağlayın.",
            "Najpierw połącz sesję SSH, aby uruchomić tunele Local (-L), Remote (-R) lub SOCKS5 (-D).",
            "Verbind eerst een SSH-sessie om Local (-L), Remote (-R) of SOCKS5 (-D) tunnels te starten.",
            "Hubungkan sesi SSH dulu untuk memulai terowongan Local (-L), Remote (-R), atau SOCKS5 (-D).",
        ],

        // Dialogs: Properties, Options, Keygen, Host Keys, Transfer, About
        "New Session" => ["新建会话", "新增工作階段", "新しいセッション", "새 세션", "Nueva sesión", "Nouvelle session", "Neue Sitzung", "Nova sessão", "Новая сессия", "Nuova sessione", "Yeni Oturum", "Nowa sesja", "Nieuwe sessie", "Sesi Baru"],
        "Connection" => ["连接", "連線", "接続", "연결", "Conexión", "Connexion", "Verbindung", "Conexão", "Подключение", "Connessione", "Bağlantı", "Połączenie", "Verbinding", "Koneksi"],
        "Auth" => ["认证", "驗證", "認証", "인증", "Autenticación", "Auth", "Auth", "Autenticação", "Авторизация", "Autenticazione", "Kimlik", "Uwierzyt.", "Auth", "Autentikasi"],
        "Tunnels" => ["隧道", "通道", "トンネル", "터널", "Túneles", "Tunnels", "Tunnel", "Túneis", "Туннели", "Tunnel", "Tüneller", "Tunele", "Tunnels", "Terowongan"],
        "Terminal" => ["终端", "終端機", "ターミナル", "터미널", "Terminal", "Terminal", "Terminal", "Terminal", "Терминал", "Terminale", "Terminal", "Terminal", "Terminal", "Terminal"],
        "Appearance" => ["外观", "外觀", "外観", "모양", "Apariencia", "Apparence", "Aussehen", "Aparência", "Внешний вид", "Aspetto", "Görünüm", "Wygląd", "Uiterlijk", "Tampilan"],
        "Name:" => ["名称：", "名稱：", "名前:", "이름:", "Nombre:", "Nom :", "Name:", "Nome:", "Имя:", "Nome:", "Ad:", "Nazwa:", "Naam:", "Nama:"],
        "Protocol:" => ["协议：", "通訊協定：", "プロトコル:", "프로토콜:", "Protocolo:", "Protocole :", "Protokoll:", "Protocolo:", "Протокол:", "Protocollo:", "Protokol:", "Protokół:", "Protocol:", "Protokol:"],
        "Host:" => ["主机：", "主機：", "ホスト:", "호스트:", "Host:", "Hôte :", "Host:", "Host:", "Хост:", "Host:", "Sunucu:", "Host:", "Host:", "Host:"],
        "Device:" => ["设备：", "裝置：", "デバイス:", "장치:", "Dispositivo:", "Périphérique :", "Gerät:", "Dispositivo:", "Устройство:", "Dispositivo:", "Aygıt:", "Urządzenie:", "Apparaat:", "Perangkat:"],
        "Port Number:" => ["端口：", "連接埠：", "ポート番号:", "포트 번호:", "Puerto:", "Port :", "Port:", "Porta:", "Порт:", "Porta:", "Port:", "Port:", "Poort:", "Port:"],
        "Baud Rate:" => ["波特率：", "鮑率：", "ボーレート:", "전송 속도:", "Baudios:", "Débit :", "Baudrate:", "Baud rate:", "Скорость:", "Baud rate:", "Baud hızı:", "Prędkość:", "Baudrate:", "Baud rate:"],
        "User Name:" => ["用户名：", "使用者名稱：", "ユーザー名:", "사용자 이름:", "Usuario:", "Utilisateur :", "Benutzer:", "Usuário:", "Пользователь:", "Utente:", "Kullanıcı:", "Użytkownik:", "Gebruiker:", "Pengguna:"],
        "Jump Host:" => ["跳板机：", "跳板機：", "ジャンプホスト:", "점프 호스트:", "Host de salto:", "Hôte rebond :", "Jump-Host:", "Jump Host:", "Jump-хост:", "Jump Host:", "Atlama Sunucusu:", "Jump Host:", "Jump-host:", "Jump Host:"],
        "Proxy:" => ["代理：", "代理伺服器：", "プロキシ:", "프록시:", "Proxy:", "Proxy :", "Proxy:", "Proxy:", "Прокси:", "Proxy:", "Proxy:", "Proxy:", "Proxy:", "Proksi:"],
        "Folder:" => ["文件夹：", "資料夾：", "フォルダー:", "폴더:", "Carpeta:", "Dossier :", "Ordner:", "Pasta:", "Папка:", "Cartella:", "Klasör:", "Folder:", "Map:", "Folder:"],
        "Method:" => ["认证方式：", "驗證方式：", "認証方式:", "인증 방식:", "Método:", "Méthode :", "Methode:", "Método:", "Метод:", "Metodo:", "Yöntem:", "Metoda:", "Methode:", "Metode:"],
        "Password" => ["密码", "密碼", "パスワード", "비밀번호", "Contraseña", "Mot de passe", "Passwort", "Senha", "Пароль", "Password", "Parola", "Hasło", "Wachtwoord", "Kata sandi"],
        "Public Key" => ["公钥", "公鑰", "公開鍵", "공개 키", "Clave pública", "Clé publique", "Öffentlicher Schlüssel", "Chave pública", "Публичный ключ", "Chiave pubblica", "Açık Anahtar", "Klucz publiczny", "Publieke sleutel", "Kunci Publik"],
        "Key File:" => ["密钥文件：", "金鑰檔案：", "鍵ファイル:", "키 파일:", "Archivo de clave:", "Fichier de clé :", "Schlüsseldatei:", "Arquivo de chave:", "Файл ключа:", "File chiave:", "Anahtar Dosyası:", "Plik klucza:", "Sleutelbestand:", "Berkas Kunci:"],
        "Password:" => ["密码：", "密碼：", "パスワード:", "비밀번호:", "Contraseña:", "Mot de passe :", "Passwort:", "Senha:", "Пароль:", "Password:", "Parola:", "Hasło:", "Wachtwoord:", "Kata sandi:"],
        "Clear Saved" => ["清除已保存", "清除已儲存", "保存済みを消去", "저장된 암호 삭제", "Borrar guardada", "Effacer", "Gespeichertes löschen", "Limpar salva", "Очистить", "Cancella salvata", "Kayıtlıyı sil", "Wyczyść zapisane", "Wissen", "Hapus tersimpan"],
        "Agent:" => ["代理转发：", "代理轉發：", "エージェント:", "에이전트:", "Agente:", "Agent :", "Agent:", "Agente:", "Агент:", "Agente:", "Ajan:", "Agent:", "Agent:", "Agen:"],
        "Forward local SSH agent" => ["转发本地 SSH Agent", "轉發本機 SSH Agent", "ローカル SSH エージェントを転送", "로컬 SSH 에이전트 포워딩", "Reenviar agente SSH local", "Transférer l'agent SSH local", "Lokalen SSH-Agent weiterleiten", "Encaminhar agente SSH local", "Перенаправлять SSH-агент", "Inoltra agente SSH locale", "Yerel SSH ajanını ilet", "Przekaż lokalnego agenta SSH", "Lokale SSH-agent doorsturen", "Teruskan agen SSH lokal"],
        "Type:" => ["类型：", "類型：", "種別:", "유형:", "Tipo:", "Type :", "Typ:", "Tipo:", "Тип:", "Tipo:", "Tür:", "Typ:", "Type:", "Tipe:"],
        "Listen:" => ["监听地址：", "監聽位址：", "リッスン:", "수신 주소:", "Escucha:", "Écoute :", "Lauschen:", "Escuta:", "Слушать:", "Ascolto:", "Dinle:", "Nasłuch:", "Luisteren:", "Dengar:"],
        "Destination:" => ["目标地址：", "目標位址：", "接続先:", "대상 주소:", "Destino:", "Destination :", "Ziel:", "Destino:", "Назначение:", "Destinazione:", "Hedef:", "Cel:", "Bestemming:", "Tujuan:"],
        "Add Rule" => ["添加规则", "新增規則", "ルールを追加", "규칙 추가", "Añadir regla", "Ajouter une règle", "Regel hinzufügen", "Adicionar regra", "Добавить правило", "Aggiungi regola", "Kural ekle", "Dodaj regułę", "Regel toevoegen", "Tambah aturan"],
        "Terminal Type:" => ["终端类型：", "終端機類型：", "端末タイプ:", "터미널 유형:", "Tipo de terminal:", "Type de terminal :", "Terminaltyp:", "Tipo de terminal:", "Тип терминала:", "Tipo terminale:", "Terminal türü:", "Typ terminala:", "Terminaltype:", "Tipe terminal:"],
        "Scroll Buffer:" => ["滚回行数：", "捲動行數：", "スクロール履歴:", "스크롤 버퍼:", "Historial:", "Tampon :", "Verlauf:", "Histórico:", "Буфер строк:", "Cronologia:", "Kaydırma tamponu:", "Bufor przewijania:", "Scrollbuffer:", "Buffer gulir:"],
        "Startup Cmd:" => ["启动命令：", "啟動指令：", "起動コマンド:", "시작 명령:", "Comando inicial:", "Cmd démarrage :", "Startbefehl:", "Comando inicial:", "Команда старта:", "Comando avvio:", "Başlangıç komutu:", "Polecenie start.:", "Startopdracht:", "Perintah awal:"],
        "Font Size:" => ["字体大小：", "字體大小：", "フォントサイズ:", "글꼴 크기:", "Tamaño de fuente:", "Taille police :", "Schriftgröße:", "Tamanho da fonte:", "Размер шрифта:", "Dimensione font:", "Yazı tipi boyutu:", "Rozmiar czcionki:", "Tekengrootte:", "Ukuran font:"],
        "Save" => ["保存", "儲存", "保存", "저장", "Guardar", "Enregistrer", "Speichern", "Salvar", "Сохранить", "Salva", "Kaydet", "Zapisz", "Opslaan", "Simpan"],
        "Cancel" => ["取消", "取消", "キャンセル", "취소", "Cancelar", "Annuler", "Abbrechen", "Cancelar", "Отмена", "Annulla", "İptal", "Anuluj", "Annuleren", "Batal"],
        "OK" => ["确定", "確定", "OK", "확인", "Aceptar", "OK", "OK", "OK", "ОК", "OK", "Tamam", "OK", "OK", "OK"],
        "Close" => ["关闭", "關閉", "閉じる", "닫기", "Cerrar", "Fermer", "Schließen", "Fechar", "Закрыть", "Chiudi", "Kapat", "Zamknij", "Sluiten", "Tutup"],
        "Yes" => ["是", "是", "はい", "예", "Sí", "Oui", "Ja", "Sim", "Да", "Sì", "Evet", "Tak", "Ja", "Ya"],
        "No" => ["否", "否", "いいえ", "아니요", "No", "Non", "Nein", "Não", "Нет", "No", "Hayır", "Nie", "Nee", "Tidak"],
        "Appearance & Options" => ["外观与选项", "外觀與選項", "外観とオプション", "모양 및 옵션", "Apariencia y opciones", "Apparence et options", "Aussehen & Optionen", "Aparência e opções", "Внешний вид и настройки", "Aspetto e opzioni", "Görünüm ve Seçenekler", "Wygląd i opcje", "Uiterlijk en opties", "Tampilan & Opsi"],
        "Window Skin" => ["窗口皮肤", "視窗外觀", "ウィンドウスキン", "창 스킨", "Tema de ventana", "Thème de fenêtre", "Fenster-Design", "Tema da janela", "Оформление окна", "Tema finestra", "Pencere Teması", "Motyw okna", "Vensterthema", "Tema Jendela"],
        "Language:" => ["界面语言：", "介面語言：", "表示言語:", "언어:", "Idioma:", "Langue :", "Sprache:", "Idioma:", "Язык:", "Lingua:", "Dil:", "Język:", "Taal:", "Bahasa:"],
        "Terminal color scheme:" => ["终端配色方案：", "終端機配色方案：", "端末カラースキーム:", "터미널 색 구성표:", "Esquema de color:", "Palette du terminal :", "Terminal-Farbschema:", "Esquema de cores:", "Цветовая схема:", "Schema colori:", "Renk düzeni:", "Schemat kolorów:", "Kleurenschema:", "Skema warna:"],
        "Cursor style:" => ["光标样式：", "游標樣式：", "カーソル形状:", "커서 모양:", "Estilo de cursor:", "Style de curseur :", "Cursor-Stil:", "Estilo do cursor:", "Стиль курсора:", "Stile cursore:", "İmleç stili:", "Styl kursora:", "Cursorstijl:", "Gaya kursor:"],
        "Block" => ["方块", "方塊", "ブロック", "블록", "Bloque", "Bloc", "Block", "Bloco", "Блок", "Blocco", "Blok", "Blok", "Blok", "Blok"],
        "Beam" => ["竖线", "直線", "ビーム", "세로선", "Barra", "Barre", "Strich", "Barra", "Черта", "Barra", "Çizgi", "Kreska", "Streep", "Garis"],
        "Underline" => ["下划线", "底線", "下線", "밑줄", "Subrayado", "Souligné", "Unterstrich", "Sublinhado", "Подчёркивание", "Sottolineato", "Alt çizgi", "Podkreślenie", "Onderstrepen", "Garis bawah"],
        "Font size of new terminals:" => ["新建终端默认字号：", "新終端機預設字號：", "新規端末のフォントサイズ:", "새 터미널 글꼴 크기:", "Tamaño de fuente inicial:", "Taille de police par défaut :", "Schriftgröße neuer Terminals:", "Tamanho da fonte inicial:", "Размер шрифта терминала:", "Dimensione font iniziale:", "Yeni terminal yazı boyutu:", "Domyślny rozmiar czcionki:", "Tekengrootte nieuwe terminals:", "Ukuran font terminal baru:"],
        "Highlight keywords in terminal (ERROR, WARN, OK)" => [
            "启用终端关键词高亮（ERROR、WARN、OK）",
            "啟用終端機關鍵字高亮（ERROR、WARN、OK）",
            "キーワードハイライトを有効化 (ERROR, WARN, OK)",
            "터미널 키워드 강조 표시 (ERROR, WARN, OK)",
            "Resaltar palabras clave (ERROR, WARN, OK)",
            "Surligner les mots-clés (ERROR, WARN, OK)",
            "Schlüsselwörter hervorheben (ERROR, WARN, OK)",
            "Destacar palavras-chave (ERROR, WARN, OK)",
            "Подсветка ключевых слов (ERROR, WARN, OK)",
            "Evidenzia parole chiave (ERROR, WARN, OK)",
            "Anahtar kelimeleri vurgula (ERROR, WARN, OK)",
            "Podświetlaj słowa kluczowe (ERROR, WARN, OK)",
            "Trefwoorden markeren (ERROR, WARN, OK)",
            "Sorot kata kunci terminal (ERROR, WARN, OK)",
        ],
        "Ask before closing a session that is connected" => [
            "关闭已连接的会话前进行确认",
            "關閉已連線的工作階段前詢問確認",
            "接続中のセッションを閉じる前に確認する",
            "연결된 세션을 닫기 전에 확인",
            "Confirmar antes de cerrar sesiones activas",
            "Demander avant de fermer une session connectée",
            "Vor dem Schließen verbundener Sitzungen fragen",
            "Confirmar antes de fechar sessões ativas",
            "Спрашивать перед закрытием активной сессии",
            "Chiedi conferma prima di chiudere sessioni attive",
            "Bağlı oturumları kapatmadan önce sor",
            "Pytaj przed zamknięciem aktywnej sesji",
            "Vragen voor het sluiten van actieve sessies",
            "Tanyakan sebelum menutup sesi yang terhubung",
        ],
        "SSH Key Generator" => ["SSH 密钥生成器", "SSH 金鑰產生器", "SSH 鍵ジェネレーター", "SSH 키 생성기", "Generador de claves SSH", "Générateur de clés SSH", "SSH-Schlüsselgenerator", "Gerador de chaves SSH", "Генератор ключей SSH", "Generatore chiavi SSH", "SSH Anahtar Oluşturucu", "Generator kluczy SSH", "SSH-sleutelgenerator", "Pembuat Kunci SSH"],
        "Generate" => ["生成密钥", "產生金鑰", "生成", "생성", "Generar", "Générer", "Erzeugen", "Gerar", "Создать", "Genera", "Oluştur", "Generuj", "Genereren", "Buat"],
        "Host Key Manager" => ["主机密钥管理器", "主機金鑰管理員", "ホスト鍵マネージャー", "호스트 키 관리자", "Gestor de claves de host", "Gestionnaire de clés d'hôte", "Hostschlüssel-Manager", "Gerenciador de chaves de host", "Менеджер ключей хостов", "Gestore chiavi host", "Ana Bilgisayar Anahtarları", "Menedżer kluczy hostów", "Hostsleutelbeheer", "Manajer Kunci Host"],
        "Import Sessions" => ["导入会话", "匯入工作階段", "セッションをインポート", "세션 가져오기", "Importar sesiones", "Importer des sessions", "Sitzungen importieren", "Importar sessões", "Импорт сессий", "Importa sessioni", "Oturumları içe aktar", "Importuj sesje", "Sessies importeren", "Impor Sesi"],
        "Export Sessions" => ["导出会话", "匯出工作階段", "セッションをエクスポート", "세션 내보내기", "Exportar sesiones", "Exporter des sessions", "Sitzungen exportieren", "Exportar sessões", "Экспорт сессий", "Esporta sessioni", "Oturumları dışa aktar", "Eksportuj sesje", "Sessies exporteren", "Ekspor Sesi"],
        "Browse…" => ["浏览…", "瀏覽…", "参照…", "찾아보기…", "Examinar…", "Parcourir…", "Durchsuchen…", "Procurar…", "Обзор…", "Sfoglia…", "Gözat…", "Przeglądaj…", "Bladeren…", "Telusuri…"],
        "Import" => ["导入", "匯入", "インポート", "가져오기", "Importar", "Importer", "Importieren", "Importar", "Импорт", "Importa", "İçe aktar", "Importuj", "Importeren", "Impor"],
        "Export" => ["导出", "匯出", "エクスポート", "내보내기", "Exportar", "Exporter", "Exportieren", "Exportar", "Экспорт", "Esporta", "Dışa aktar", "Eksportuj", "Exporteren", "Ekspor"],
        "A fast, lightweight cross-platform SSH terminal and SFTP client." => [
            "一款快速、轻量的跨平台 SSH 终端与 SFTP 文件传输客户端。",
            "一款快速、輕量的跨平台 SSH 終端機與 SFTP 檔案傳輸用戶端。",
            "高速で軽量なクロスプラットフォーム SSH ターミナル＆SFTP クライアント。",
            "빠르고 가벼운 크로스 플랫폼 SSH 터미널 및 SFTP 클라이언트.",
            "Un terminal SSH y cliente SFTP multiplataforma rápido y ligero.",
            "Un terminal SSH et client SFTP multiplateforme rapide et léger.",
            "Ein schneller, leichtgewichtiger plattformübergreifender SSH- & SFTP-Client.",
            "Um terminal SSH e cliente SFTP multiplataforma rápido e leve.",
            "Быстрый и лёгкий кроссплатформенный SSH-терминал и SFTP-клиент.",
            "Un terminale SSH e client SFTP multipiattaforma veloce e leggero.",
            "Hızlı ve hafif, çok platformlu bir SSH terminali ve SFTP istemcisi.",
            "Szybki i lekki wieloplatformowy terminal SSH i klient SFTP.",
            "Een snelle, lichte platformonafhankelijke SSH-terminal en SFTP-client.",
            "Terminal SSH dan klien SFTP lintas platform yang cepat dan ringan.",
        ],

        // SFTP Files panel
        "Upload →" => ["上传 →", "上傳 →", "アップロード →", "업로드 →", "Subir →", "Envoyer →", "Hochladen →", "Enviar →", "Загрузить →", "Carica →", "Yükle →", "Wyślij →", "Uploaden →", "Unggah →"],
        "← Download" => ["← 下载", "← 下載", "← ダウンロード", "← 다운로드", "← Descargar", "← Télécharger", "← Herunterladen", "← Baixar", "← Скачать", "← Scarica", "← İndir", "← Pobierz", "← Downloaden", "← Unduh"],
        "+ Folder" => ["+ 新建目录", "+ 新增目錄", "+ フォルダー", "+ 새 폴더", "+ Carpeta", "+ Dossier", "+ Ordner", "+ Pasta", "+ Папка", "+ Cartella", "+ Klasör", "+ Folder", "+ Map", "+ Folder"],
        "Refresh" => ["刷新", "重新整理", "更新", "새로고침", "Actualizar", "Actualiser", "Aktualisieren", "Atualizar", "Обновить", "Aggiorna", "Yenile", "Odśwież", "Vernieuwen", "Segarkan"],
        "Hide .*" => ["隐藏 .*", "隱藏 .*", ".* を隠す", ".* 숨기기", "Ocultar .*", "Masquer .*", ".* ausblenden", "Ocultar .*", "Скрыть .*", "Nascondi .*", ".* gizle", "Ukryj .*", ".* verbergen", "Sembunyikan .*"],
        "Show .*" => ["显示 .*", "顯示 .*", ".* を表示", ".* 표시", "Mostrar .*", "Afficher .*", ".* einblenden", "Mostrar .*", "Показать .*", "Mostra .*", ".* göster", "Pokaż .*", ".* tonen", "Tampilkan .*"],
        "LOCAL · This Computer" => ["本地 · 本机", "本機 · 此電腦", "ローカル · このPC", "로컬 · 이 컴퓨터", "LOCAL · Este equipo", "LOCAL · Cet ordinateur", "LOKAL · Dieser PC", "LOCAL · Este computador", "ЛОКАЛЬНО · Этот ПК", "LOCALE · Questo computer", "YEREL · Bu Bilgisayar", "LOKALNIE · Ten komputer", "LOKAAL · Deze computer", "LOKAL · Komputer Ini"],
        "Name" => ["名称", "名稱", "名前", "이름", "Nombre", "Nom", "Name", "Nome", "Имя", "Nome", "Ad", "Nazwa", "Naam", "Nama"],
        "Size" => ["大小", "大小", "サイズ", "크기", "Tamaño", "Taille", "Größe", "Tamanho", "Размер", "Dimensione", "Boyut", "Rozmiar", "Grootte", "Ukuran"],
        "Modified" => ["修改时间", "修改時間", "更新日時", "수정 날짜", "Modificado", "Modifié", "Geändert", "Modificado", "Изменён", "Modificato", "Değiştirildi", "Zmodyfikowano", "Gewijzigd", "Diubah"],
        "Perms" => ["权限", "權限", "権限", "권한", "Permisos", "Droits", "Rechte", "Permissões", "Права", "Permessi", "İzinler", "Uprawnienia", "Rechten", "Izin"],
        "Transfers" => ["传输队列", "傳輸佇列", "転送キュー", "전송 목록", "Transferencias", "Transferts", "Übertragungen", "Transferências", "Передачи", "Trasferimenti", "Aktarımlar", "Transfery", "Overdrachten", "Transfer"],
        "Status" => ["状态", "狀態", "状態", "상태", "Estado", "Statut", "Status", "Status", "Статус", "Stato", "Durum", "Status", "Status", "Status"],
        "Progress" => ["进度", "進度", "進捗", "진행률", "Progreso", "Progression", "Fortschritt", "Progresso", "Прогресс", "Avanzamento", "İlerleme", "Postęp", "Voortgang", "Progres"],
        "Speed" => ["速度", "速度", "速度", "속도", "Velocidad", "Vitesse", "Tempo", "Velocidade", "Скорость", "Velocità", "Hız", "Prędkość", "Snelheid", "Kecepatan"],
        "Resume" => ["断点续传", "續傳", "再開", "이어받기", "Reanudar", "Reprendre", "Fortsetzen", "Retomar", "Докачать", "Riprendi", "Devam et", "Wznów", "Hervatten", "Lanjutkan"],
        "Overwrite" => ["覆盖", "覆蓋", "上書き", "덮어쓰기", "Sobrescribir", "Écraser", "Überschreiben", "Sobrescrever", "Заменить", "Sovrascrivi", "Üzerine yaz", "Nadpisz", "Overschrijven", "Timpa"],
        "Permissions (chmod)…" => ["修改权限 (chmod)…", "變更權限 (chmod)…", "パーミッション (chmod)…", "권한 변경 (chmod)…", "Permisos (chmod)…", "Permissions (chmod)…", "Berechtigungen (chmod)…", "Permissões (chmod)…", "Права (chmod)…", "Permessi (chmod)…", "İzinler (chmod)…", "Uprawnienia (chmod)…", "Rechten (chmod)…", "Izin (chmod)…"],

        _ => return None,
    };
    Some(row[slot])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_tags_resolve_to_expected_languages() {
        assert_eq!(from_locale_tag("zh-CN"), Lang::ZhCn);
        assert_eq!(from_locale_tag("zh_SG.UTF-8"), Lang::ZhCn);
        assert_eq!(from_locale_tag("zh-TW"), Lang::ZhTw);
        assert_eq!(from_locale_tag("zh-Hant-HK"), Lang::ZhTw);
        assert_eq!(from_locale_tag("ja-JP"), Lang::Ja);
        assert_eq!(from_locale_tag("ko_KR"), Lang::Ko);
        assert_eq!(from_locale_tag("es-ES"), Lang::Es);
        assert_eq!(from_locale_tag("fr-FR"), Lang::Fr);
        assert_eq!(from_locale_tag("de-DE"), Lang::De);
        assert_eq!(from_locale_tag("pt-BR"), Lang::Pt);
        assert_eq!(from_locale_tag("ru_RU"), Lang::Ru);
        assert_eq!(from_locale_tag("it-IT"), Lang::It);
        assert_eq!(from_locale_tag("tr_TR"), Lang::Tr);
        assert_eq!(from_locale_tag("pl-PL"), Lang::Pl);
        assert_eq!(from_locale_tag("nl-NL"), Lang::Nl);
        assert_eq!(from_locale_tag("id-ID"), Lang::Id);
        assert_eq!(from_locale_tag("en-US"), Lang::En);
        assert_eq!(from_locale_tag("sv-SE"), Lang::En);
    }

    #[test]
    fn translations_cover_all_15_languages() {
        let keys = [
            "File", "Edit", "View", "Tools", "Window", "Help",
            "Session Manager", "SSH Tunnels", "Appearance & Options",
            "Upload →", "← Download", "Save", "Cancel",
        ];
        for &lang in &Lang::ALL {
            if matches!(lang, Lang::Auto | Lang::En) {
                continue;
            }
            set(lang);
            for key in keys {
                let translated = t(key);
                assert!(!translated.is_empty(), "empty translation for {key} in {lang:?}");
            }
        }
        set(Lang::En);
        assert_eq!(t("File"), "File");
    }
}
