# Akış kurma penceresinin, düzenleyicisinin ve şablonlarının metinleri (apps/web/src/flows/setupWords.ts): web.ftl ile değil, pencereyle
# gelir. Akış sayfasının, panonun ya da bir ret yanıtının da söyledikleri web.ftl içindedir.
flow-at-once = Aynı anda en fazla
# Akış kur, makineler listesi: bu cihazın imzasını reddeden makine.
flow-machine-untrusted = Bu cihaza henüz güvenmiyor; burada imzalanan akış için iş yapmaz.
flow-sign-preview-failed = Önizleme hazırlanamadı. “Akışı başlat” düğmesine yeniden basın.
flow-machines-own = Makinenin akış iznini nasıl değiştireceğinizi görmek için Yönet’i açın.
flow-setup-title = Akış kur
flow-setup-signed = Bu cihazın anahtarıyla imzalanır
flow-setup-replaces = Bu, { $name } akışının yerini alır. Verdiği görevler ajanlarında kalır.
flow-setup-replaces-keep = Verdiği görevler ajanlarında kalır.
flow-setup-changed-elsewhere = Kurulumu açtıktan sonra bu akış değiştirildi. Burada imzalamak o değişikliğin yerine geçer.
flow-setup-start-again-current = Geçerli akıştan yeniden başla
flow-setup-sent-in-force-newer = Bağlantı kopmadan önce gönderdiğiniz akış artık yürürlükte. Sonraki değişiklikleriniz burada duruyor; Akışı başlat onları imzalar.
flow-sign-changed-elsewhere = Kurulumu açtıktan sonra akış değiştirildi; bu, o değişikliğin yerine geçer.
flow-setup-place = Yürürlükteki akışlarla
flow-setup-place-add = { $count ->
    [one] Yürürlükteki akışın yanına ekle
   *[other] Yürürlükteki { $count } akışın yanına ekle
}
flow-setup-place-replace = { $name } yerine geçsin
flow-setup-replaces-all = Bu, yürürlükteki her akışın yerine geçer: { $names }. Verdikleri görevler ajanlarında kalır.
flow-sign-beside = { $names } ile yan yana çalışır.
flow-sign-replaces-all = Yürürlükteki her akışın yerine geçer: { $names }.
flow-setup-from = Başlangıç
flow-setup-from-template = Şablon
flow-setup-from-paste = Yapıştır
flow-templates-title = Şablonlar
flow-draft-failed = Testler başarısız oldu. Çıktı aşağıda.
flow-draft-reviewed = Bir görev incelemeden geçti.
flow-draft-tested = Bir görev testlerden ve incelemenizden geçti.
flow-draft-coverage-failed = Testler başarısız oldu veya satırların %80’inden azını kapsıyor. Çıktı aşağıda.
flow-draft-covered = Bir görev kapsama denetiminden ve incelemeden geçti.
flow-draft-late = Bir görev iki saattir sürüyor ve henüz rapor gelmedi.
flow-draft-unblocked = Geri verilen bir görev tamamlandı ve incelemenizden geçti.
flow-draft-returned = Kişi bu işi geri gönderdi. Görevi yeniden okuyun: değişmiş olabilir. Raporunuzda şimdi neyin farklı olduğunu söyleyin.
flow-template-lead-dev-review = Geliştir, test et, incele
flow-template-lead-dev-review-about = Bir geliştirici görevi yapar, testler geçmelidir, bir inceleyen bakar, sonra siz karar verirsiniz.
flow-template-dev-review = Geliştir ve incele
flow-template-dev-review-about = Bir geliştirici görevi yapar, bir inceleyen bakar, sonra siz karar verirsiniz. Komut çalışmaz.
flow-template-dev-tests = Tek geliştirici, testler karar verir
flow-template-dev-tests-about = Bir geliştirici görevi yapar ve testler geçmelidir, sonra siz karar verirsiniz. İnceleyen yok.
flow-template-coverage-review = Kapsama ölçülen testler, sonra inceleme
flow-template-coverage-review-about = Geliştir, test et, incele gibi; ama testler satırların en az %80'ini de kapsamalıdır.
flow-template-timed-dev-review = Süre sınırlı geliştir ve incele
flow-template-timed-dev-review-about = Geliştir ve incele; bir görev iki saat rapor vermeden kalırsa lidere haber verilir.
flow-template-unblock = Geri verilen görevleri çöz
flow-template-unblock-about = Bir ajanın bir gerekçeyle geri verdiği görevleri alır ve yeniden bir geliştiriciye verir, sonra siz karar verirsiniz.
flow-setup-reset-confirm = Bu değişikliklerin yerine şablon koyulsun mu?
flow-setup-reset-go = Değiştir
flow-setup-reset-keep = Değişiklikleri koru
flow-setup-text = Akışın metni
flow-setup-edit-text = Metin olarak düzenle
flow-setup-show-steps = Adımları göster
flow-setup-checks-where = { $count ->
    [one] { $steps }. adım, görevi tutan ajanın makinesinde çalışır.
   *[other] { $steps }. adımlar, görevi tutan ajanın makinesinde çalışır.
}
flow-setup-limits = Sınırlar
flow-setup-limit-tasks = Görevler
flow-setup-limit-steps = Görev başına adım
flow-setup-limit-checks = Saatte denetim
flow-setup-limit-for = Süre
flow-setup-skip-off = Kapalı: akış onları atlar.
flow-setup-skip-on = Açık: akış onlara da görev verebilir.
flow-setup-only-these = Yalnızca bu imzalı adımlar çalışır. Akışı sonradan değiştirmek için yeniden kurulması gerekir.
flow-setup-warn-no-machines = Henüz hiçbir makine görev alamıyor. Bir makinenin { machine-flow-title } bölümünde “{ machine-flow-give }” veya “{ machine-flow-check }” seçin.
flow-setup-warn-part-off = { $part }, akışın kapalı olduğu { $machines } üzerinde çalışıyor. { machine-flow-title } bölümünde “{ machine-flow-give }” veya “{ machine-flow-check }” seçin.
flow-setup-warn-no-checks = { $count ->
    [one] Henüz hiçbir makine denetime izin vermiyor. { $steps }. adım için görevi tutan ajanın makinesinde “{ machine-flow-check }” seçin.
   *[other] Henüz hiçbir makine denetime izin vermiyor. { $steps }. adımlar için görevi tutan ajanın makinesinde “{ machine-flow-check }” seçin.
}
flow-setup-warn-part-no-checks = { $count ->
    [one] { $part }, denetimlerin kapalı olduğu { $machines } üzerinde görev alabilir. { $steps }. adımın orada çalışması için { machine-flow-title } bölümünde “{ machine-flow-check }” seçin.
   *[other] { $part }, denetimlerin kapalı olduğu { $machines } üzerinde görev alabilir. { $steps }. adımların orada çalışması için { machine-flow-title } bölümünde “{ machine-flow-check }” seçin.
}
flow-sign-title = “{ $name }” akışı imzalanıp başlatılsın mı?
flow-sign-identity-device = Bu cihazla imzalanır ({ $device }) · proje: { $project } · { $name } ({ $sha })
flow-sign-identity = Bu cihazla imzalanır · proje: { $project } · { $name } ({ $sha })
flow-sign-replaces = { $name } ({ $state }) akışının yerini alır.
flow-sign-replaces-left = { $name } ({ $state }, { $left }) akışının yerini alır.
flow-sign-left-hours = { $hours } saat kaldı, { $time } saatine kadar
flow-sign-left-hm = { $hours } sa { $minutes } dk kaldı, { $time } saatine kadar
flow-sign-left-min = { $minutes } dk kaldı, { $time } saatine kadar
flow-sign-take = Görev alımı
flow-sign-take-label = { $n }. adım: { $column }, “{ $label }” etiketli
flow-sign-take-any = { $n }. adım: { $column }, tüm etiketler
flow-sign-checks = Denetimler
flow-sign-checks-none = Yok
flow-sign-check-step = { $n }. adım:
flow-sign-check-meta = klasör { $dir } · { $seconds } sn
flow-sign-check-env = ortam: { $names }
flow-sign-check-env-clean = temiz ortam (PATH, HOME)
flow-sign-check-exit0 = çıkış kodu 0 ise geçer
flow-sign-check-context = Her denetim o makinenin kullanıcısı olarak ajanın çalışma klasöründe, varsa ajanın kısıtlamasıyla (makine bunu uygulayamıyorsa hiç çalışmaz), ek onay istemeden ve temizlenmiş bir ortamla (PATH, HOME ve yukarıda listelenen değişkenler) çalışır.
flow-sign-limits-line = { $tasks } görev · görev başına { $steps } adım · saatte { $checks } denetim
flow-sign-until = { $time } saatine kadar
flow-sign-part-role = { $role } ({ $agents })
flow-sign-holder-running = { $who } — çalışıyor
flow-sign-holder-stopped = { $who } — çalışmıyor
flow-sign-skip-on = İzin sormadan çalışan ajanlara da görev verilebilir.
flow-sign-skip-off = İzin sormadan çalışan ajanlar atlanır.
flow-sign-says = Gönderdiği metinler
flow-sign-says-none = Yok
flow-sign-message = { $n }. adım ({ $to }): “{ $text }”
flow-sign-back-note = { $from }. → { $to }. adım: “{ $note }”
flow-sign-back-note-tail = { $from }. → { $to }. adım: “{ $note }” + denetim çıktısı
flow-sign-actions = Kendi başına
flow-sign-actions-line = En çok { $tasks } yeni görev alabilir, bağlı işlere görev verebilir, kartları taşıyabilir ve mesaj gönderebilir. İnceleme kapalı bir görev listesinde geri dönüş yolu, kendi akışının verdiği bir kartı yeniden açıp tekrar verebilir; İnceleme’deki bir kart kişide kalır ve akış İnceleme’yi kabul edemez.
flow-sign-machines-none = Yok
flow-sign-machine = { $machine } ({ $choice })
flow-sign-stop-label = Durdurma
flow-sign-stop-line = Akışı istediğiniz zaman görev listesindeki akış çubuğundan ya da Akış sayfasındaki Durdur düğmesinden durdurabilirsiniz. Verilmiş işler ajanlarında kalır.
flow-sign-stop-many = Akışı istediğiniz zaman Akış sayfasından durdurabilirsiniz. Verilmiş işler ajanlarında kalır.
flow-sign-stale = Bu onayın süresi doldu. İmzalamadan önce yeniden gözden geçirin.
flow-sign-go = İmzala ve başlat
flow-setup-start = Akışı başlat
flow-setup-failed-title = Akış başlatılamadı.
flow-setup-part-idle = { $part } için çalışan ajan yok
flow-setup-part-again = { $part }: rolü ajanın şimdiki çalışmasına verin
flow-setup-part-none = { $part } işini kimin yapacağını seçin
flow-part-who-more = { $agent }, { $machine } (+{ $count } çalışan daha)
flow-take-matches = { $count ->
    [0] şu anda eşleşen açık görev yok
   *[other] şu anda { $count } eşleşen açık görev
}
flow-setup-more-steps = Aşağıda başka adımlar var
flow-part-choose = { $part } işini kim yapar
flow-part-roles = Roller
flow-part-agents = Tek bir ajan
flow-part-not-running = çalışmıyor
flow-part-again = yeniden çalışıyor, ama rolü önceki çalışmasında kaldı
flow-part-nobody = bu rol kimsede yok
flow-part-refused-skip = Bu ajan sormadan çalışıyor: ona görev vermek reddedilir. Aşağıdaki “İzin sormadan çalışan ajanlara da görev verebilsin” kutusunu işaretleyin ya da başka bir ajan seçin.
flow-part-choose-one = kimin yapacağını seç
flow-running-free = Sormadan işlem yapar
flow-running-label = { $role } rolü için çalışan ajan
flow-running-pick = Çalışan bir ajan seçin
flow-running-keeps = { $agent } ekipte { $role } rolünü alır. Akışı başlatmadan çıksanız bile rol ajanda kalır. Bu adımı yalnızca bu ajan üstlenir.
flow-part-other = Başkasını seç
flow-refused-at = { $step } adımı
flow-refused-at-num = { $n }. adım
flow-refused-too-large = akış 64 KiB’den uzun
flow-refused-not-toml = Akış metni okunamadı. Akış dosyasındaki metnin tamamını kopyalayıp yeniden yapıştırın.
flow-refused-format = ilk satır format = 1 demeli
flow-refused-unknown-key = “{ $key }” bir akışın parçası değil
flow-refused-missing = “{ $key }” eksik
flow-refused-argv = Komut eksik. Önce programın adını, ardından her seçeneği ayrı ayrı yazın.
flow-refused-invalid = “{ $key }” hatalı
flow-refused-duplicate = iki adımın adı { $step }
flow-refused-unknown-step = “{ $key }” olmayan bir adıma gidiyor
flow-refused-unknown-slot = “{ $key }” akışın listelemediği bir işi adlandırıyor
flow-refused-edge = “{ $key }” sınırı ya da çıktısıyla o yöne gidemez
flow-refused-branch = bir denetim kendi “Denetim geçtiyse” adımına gitmeli, ve yalnızca bir denetim gidebilir
flow-refused-unreachable = hiçbir adım ona gitmiyor
flow-setup-text-refused = Metin henüz bir akış değil
flow-setup-give-accepted = { $n }. adım, görevi siz kabul ettikten sonra bir ajana veriyor. Kabul edilen iş bitmiştir; bu adımı kaldırın
flow-setup-move-given = { $n }. adım, görevi ajana verildiği anda başka yere taşıyor. Önüne ajanı bekleyen bir adım ekleyin ya da bu adımı kaldırın
flow-setup-review-off = Bu projede İnceleme kapalı, oysa bu akış sizin İnceleme kararınızı bekliyor
## t-6175: Set up a flow's steps, editable (docs/ux/flows.md "Editing a flow").
flow-edit-comments = Adımları burada değiştirmek metni yeniden yazar; yorumları (#) kalmaz.
flow-edit-anyway = Yine de değiştir
flow-edit-refused = Değiştirilmedi: { $reason }
flow-edit-up = Yukarı taşı
flow-edit-down = Aşağı taşı
flow-edit-add = Sonrasına adım ekle
flow-edit-remove = Kaldır
flow-edit-kind-give = Bir ajana ver
flow-edit-kind-wait = Bekle
flow-edit-kind-check = Denetim çalıştır (geçti/kaldı)
flow-edit-kind-move = Listede taşı
flow-edit-kind-message = Mesaj gönder
flow-edit-kind-ask = İnceleme kararını bekle
flow-edit-kind-take = Sıradaki görevi al
flow-edit-column = Sütun
flow-edit-label = Hangi kartlar
flow-edit-label-hint = Yalnızca bu etiketi taşıyan { $column } kartları alınır.
flow-take-any-warning = “{ $column }” sütunundaki HER kartı, hangi etiketi olursa olsun alır. Yalnızca bazılarını almak için bir etiket ekleyin.
flow-edit-slot = Kime
flow-edit-wait-for = Beklenecek durum
flow-edit-wait-reported = Raporlanana kadar
flow-edit-wait-given-back = Geri verilene kadar
flow-edit-wait-review-decided = İnceleme karara bağlanana kadar
flow-edit-seconds = Sonra (saniye)
flow-edit-command = Komut
flow-edit-dir = Klasör (. = proje klasörü)
flow-edit-timeout = Süre sınırı (saniye)
flow-edit-more-in-text = Bu adımın ayarlarını ve okuduğu sayıyı “Metin olarak düzenle” bölümünde değiştirebilirsiniz.
flow-edit-to = Kime
flow-edit-to-leader = Lider
flow-edit-to-person = Siz
flow-edit-text = Metin
flow-edit-new-message = Akış bu adıma geldi.
flow-edit-ask-for = Ne için
flow-edit-ask-review = İncelemesi
flow-edit-ask-go-on = Devam edilsin mi?
flow-edit-way-next = Sonra
flow-edit-way-check = Sonra, sonucuna göre
flow-edit-way-if-true = Geçerse
flow-edit-way-if-false = Kalırsa
flow-edit-way-given-back = Geri verilirse
flow-edit-way-timeout = Süre dolarsa
flow-edit-way-returned = Geri gönderilirse
flow-edit-way-exhausted = Hakları bitince
flow-edit-way-none = Başka bir şey yok
flow-edit-max = En çok
flow-edit-times = { $count ->
    [one] bir kez
   *[other] { $count } kez
}
flow-edit-note = Not
flow-edit-tail = Denetimin çıktısını ekle
flow-edit-drag = Bu adımı taşımak için sürükleyin
flow-edit-drag-end = Bu yolun gideceği adımın üzerine sürükleyin
# ADR-0185
flow-specialist-use = Bu ajanı { $role } rolüyle kullanın. Rol değişirse veya ajan yeniden başlarsa akış sizi bekler.
flow-specialist-agent-only = Ajanı bu rol olmadan kullan
flow-specialist-stale = { $part } için uzmanı kontrol edin. Mevcut atama kullanılamıyor. Devam etmek için yeniden seçin.
flow-specialist-unavailable = { $part } için seçilen ajana ({ $who }) ulaşılamıyor. Bağlantıyı kontrol edin veya başka bir ajan seçin.
flow-specialist-session = Seçilen ajan ({ $who }) farklı bir oturumda çalışıyor. Devam etmek için { $part } seçimini yenileyin.
flow-specialist-revised = Seçilen ajanın ({ $who }) “{ $role }” rolü değişti. { $part } için yeniden seçim yapıp talimatları gözden geçirin.
flow-specialist-assignment = { $part } için onayladığınız atama bu ajanla ({ $who }) kullanılamıyor. Devam etmek için yeniden seçim yapın.
flow-specialist-review = Bu bölüm için uzmanı ve talimatları gözden geçirin. Bu seçim ek izin vermez.
flow-edit-text-required = Bu akış görsel düzenleyicide kaydedilemeyecek kadar uzun. Metin olarak düzenleyin.
flow-draft-offline = Bu makine bağlı değil. Taslağınız açık kalıyor; makine geri gelince başlatabilirsiniz.
flow-draft-reconnecting = Bu makine yeniden bağlandı. Taslağınız duruyor; makinenin bilgileri gelince başlatabilirsiniz.
