# Turkish: the words of the 3D Office. They load with it, so neither the sign-in screen nor the window carries them
# (docs/design/performance.md). A word another place shows too belongs in web.ftl; partWords.test.ts finds it.
office-title = Ofis
office-campus = Kampüs
office-campus-project = Projeye göre filtrele
office-campus-all-projects = Tüm projeler
office-campus-work = Proje işleri
office-campus-no-work = Etkin görev yok
office-campus-locations = Projenin bulunduğu binalar
office-campus-routes = Binalar arası trafik
office-campus-no-routes = Binalar arasında gösterilecek yeni mesaj yok
office-campus-route-count = Son iletilen mesajlar ({ $count })
office-campus-task-count = { $count } etkin görev
office-machine = Bina
office-floor = Kat
office-all-floors = Tüm katlar
office-reset = Görünümü sıfırla
office-view-menu = Kamera
office-fields = Saat ve etiketler
office-fullscreen = Tam ekran
office-exit-fullscreen = Tam ekrandan çık
office-unavailable = 3B kullanılamıyor. Listeden makine, proje veya ajan açabilirsiniz.
office-scene = 3B ofis. Döndürmek için sürükleyin, yakınlaşmak için kaydırın veya iki parmak kullanın, hareket etmek için ok tuşlarına, yakınlaşıp uzaklaşmak için + ve − tuşlarına basın.
office-controls = İncelemek için tıklayın · Döndürmek için sürükleyin · Yakınlaşmak için kaydırın veya iki parmak kullanın
office-controls-touch = İncelemek için dokunun · Döndürmek için sürükleyin · Yakınlaşmak için iki parmak kullanın
office-pause = Hareketi duraklat
office-play = Hareketi sürdür
office-count = { $count } bina · { $agents } ajan
office-floors = { $count } kat
office-empty-floor = Bu katta ajan yok
office-empty-building = Bu makinede proje katı yok
office-directory = Rehber
office-panel-hide = Paneli gizle
office-panel-show = Paneli göster
office-open-machine = Makineyi aç
office-open-agent = Ajanı aç
office-answer = Yanıtla
office-needs-wait = { $count } ajan bekliyor: { $names }
office-needs-wait-more = { $count } ajan bekliyor: { $names } ve { $left } ajan daha
office-needs-open-sidebar = Sizi bekleyenleri kenar çubuğunda aç
office-board = Proje görevleri
office-recent = Son mesajlar
office-asked-earlier = Daha önce sordu
office-just-now = Az önce
# t-2949: how long ago a change was, under a minute (never "0 sec").
office-changed-now = az önce
office-last-change = Son değişiklik
office-task-open = Açık
office-task-claimed = Yapılıyor
office-task-review = İnceleme
office-task-done = Bitti
office-board-count-open = { $count } açık
office-board-count-claimed = { $count } yapılıyor
office-board-count-review = { $count } incelemede
office-board-count-done = { $count } bitti
office-more-floors = { $count ->
    [one] Bu makinenin bir projesi daha gösterilmiyor.
   *[other] Bu makinenin { $count } projesi daha gösterilmiyor.
}
office-more-agents = { $count ->
    [one] Buradaki bir ajanın daha haritada masası yok.
   *[other] Buradaki { $count } ajanın daha haritada masası yok.
}
office-more-tags = { $count ->
    [one] Bir makine daha
   *[other] { $count } makine daha
}
office-more-show = Tümünü göster
office-agents = { $count } ajan
office-back-floor = { $name } katına dön
office-message-route = { $from } → { $to }
office-workspace = Çalışma alanı
office-places = Rehber
office-activity = Mesajlar
office-navigation = Ofiste gezinme
office-search = Makine, proje veya ajan ara
office-search-empty = Eşleşen konum yok
office-waiting = Sizi bekliyor ({ $count })
office-breaks = Molada
office-route-in = { $machine } içinde
office-route-between = { $from } → { $to }
office-result-count = { $total } sonuçtan { $count } tanesi gösteriliyor
office-agent = Ajan
office-message-empty = Burada gösterilecek yeni mesaj yok
office-messages-all = Tüm mesajlar
office-messages-here = Bu konumdakiler
office-visit-sender = Gönderen
office-visit-sender-for = Gönderene git: { $name }
office-visit-recipient-for = Alıcıya git: { $name }
office-show-route = Rotayı göster
office-close-route = Rotayı kapat
office-route-caption = Mesaj rotası
office-route-channel = Kanal
office-agent-workspace = Çalışma alanı
office-agent-branch = Dal
office-agent-model = Model
office-agent-parent = Başlatan
office-agent-tasks = Atanmış görevler
office-agent-checkpoint = Ara kayıt:
# Audit round 4 Gap 16: the files with changes in the agent's workspace (two agents in one workspace show the same count).
office-agent-changes = { $count ->
    [one] Çalışma alanında 1 dosya değişti
   *[other] Çalışma alanında { $count } dosya değişti
}
office-open-changes = Değişiklikleri aç
office-files-short = { $count ->
    [one] 1 dosya
   *[other] { $count } dosya
}
# Office round 5: a floor whose agents share a workspace says its changed files once, above them.
office-floor-files = { $count ->
    [one] Ajanların ortak çalışma alanında 1 dosya değişti
   *[other] Ajanların ortak çalışma alanında { $count } dosya değişti
}
# Audit round 4 Gap 17: an agent idle while it holds a task in progress: work that stopped.
office-stalled = Durdu
office-stalled-note = Görevi devam ediyor ama ajan boşta.
office-stalled-for = Görevi devam ediyor ama ajan { $time } boyunca boşta kaldı.
office-stalled-time = { $time } boşta
office-stalled-ended = { $when } bitti
office-stalled-ended-unknown = bitti
office-leases-more = { $count ->
    [one] ve bir tane daha
   *[other] ve { $count } tane daha
}
office-tasks-empty = Bu projede görev yok
office-breadcrumb = Şu anki konum
office-show-more = Daha fazla göster
office-camera-perspective = Perspektif
office-route-sender = Gönderen
office-route-recipient = Alıcı
office-recalls = İşe dönen ajanlar
office-recall-returning = Bahçeden dönüyor
office-recall-to-board = Görev listesine gidiyor
office-tally-needs-you = { $count ->
    [one] Bir ajan sizi bekliyor
   *[other] { $count } ajan sizi bekliyor
}
office-tally-working = { $count ->
    [one] Bir ajan çalışıyor
   *[other] { $count } ajan çalışıyor
}
# t-4502 (round 6 close audit gap 4): idle is an agent on a break, as the Campus counts it; finished ones are counted apart.
office-tally-idle = { $count ->
    [one] Bir ajan boşta
   *[other] { $count } ajan boşta
}
office-tally-finished = { $count ->
    [one] Bir ajan bitirdi
   *[other] { $count } ajan bitirdi
}
# t-3326 devamı: kampüsteki binanın, okunmamış mesajı olan ajan sayısı.
office-unread-agents = { $count ->
    [one] Bir ajanın okumadığı Ekip sohbeti mesajı var
   *[other] { $count } ajanın okumadığı Ekip sohbeti mesajı var
}
office-offline-agents = { $count ->
    [0] Çevrimdışı
    [one] Çevrimdışı · bir ajan
   *[other] Çevrimdışı · { $count } ajan
}
office-on-break = bahçede mola veriyor
office-campus-buildings = { $count ->
    [one] Bir bina çevrimiçi
   *[other] { $count } bina çevrimiçi
}
office-campus-buildings-some = { $count } binadan { $online } tanesi çevrimiçi
office-campus-working = { $count } çalışıyor
office-campus-idle = { $count } boşta
office-asked-now = Az önce sordu
office-labels-busiest = Duruma göre, en fazla { $count }
office-time-label = Zaman
office-time-auto = Yerel saat
office-time-day = Gündüz
office-time-evening = Akşam
office-time-night = Gece
office-tour = Tur
office-tour-stop-label = { $step }/{ $total } · { $title }
office-tour-more = Rehberde { $count } tane daha
office-labels-compact = Kısa
office-labels-full = Tam
office-labels-needs-only = Yalnızca sizi bekleyenler
office-labels-more = { $count ->
    [one] Bir ajan daha: listede göster
   *[other] { $count } ajan daha: listede göster
}
office-legend = Simgeler ve tuşlar
office-legend-building = Bina
office-legend-building-means = Makinelerinizden biri
office-legend-floor = Kat
office-legend-floor-means = O makinedeki bir proje ya da klasör
office-legend-desk = Masa
office-legend-desk-means = O kattaki bir ajan
office-legend-lights-means = Katta bir ajan sizi bekliyorsa ışık kehribar renginde, bir ajan çalışıyorsa çalışma renginde yanar.
office-legend-hub-means = Makineleriniz arasındaki mesajlar buradan geçer.
office-legend-github-means = Projelerinizdeki pull request’ler ve issue’lar
office-legend-garden = Bahçe
office-legend-garden-means = İşi olmayan ajanlar burada mola verir
office-legend-board-means = Görev sayılarını gösterir. Açık; Bekleyen, Sıradaki ve Engellenen görevlerin toplamıdır, diğerleri Yapılıyor, İnceleme ve Bitti içindir. Görevleri açmak için etiketi seçin.
office-legend-offline = Çevrimdışı makine
office-legend-keys = Kamera tuşları
office-legend-keys-means = Sahne seçiliyken ok tuşlarıyla görünümü kaydırın. Döndürmek için Shift ile bir ok tuşuna, yakınlaştırıp uzaklaştırmak için + ve − ya da Page Up ve Page Down tuşlarına basın.
office-walk-enter = İçeride yürü
office-walk-exit = Yürüyüşten çık
office-walk-help = WASD: yürü · Sürükle: etrafa bak · E: incele · Esc: çık
office-walk-scene = Yürüyüş görünümü. WASD ile ilerleyin ya da ok tuşlarıyla yürüyün ve dönün. Bakmak için sürükleyin. İncelemek için E veya Enter, yürüyüşten çıkmak için Esc tuşuna basın.
office-walk-inspect-agent = { $name } adlı ajanı incele
office-walk-pad = Yürüyüş kontrolleri
office-walk-forward = İleri git
office-walk-back = Geri git
office-walk-left = Sola git
office-walk-turn-left = Sola dön
office-walk-turn-right = Sağa dön
office-search-short = Ara
office-filter-state = Durum
office-clear-filter = Filtreyi kaldır
office-machine-count = { $count } makine
office-machine-list = Makine listesi
office-show-remaining = { $count } tane daha göster
