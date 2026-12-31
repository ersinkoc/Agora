# Görev panosu

Her projenin bir görev panosu vardır. **Bekleyen** sütunundan **Bitti** sütununa kadar görevleri izleyebilir, ajanlara iş verebilir ve ilerledikçe raporlarını okuyabilirsiniz.

## 1. Panoyu açın

Gezinme çubuğundan **Projeler** bölümüne geçin, listeden projenizi seçin ve **Genel bakış** yanındaki **Görevler** sekmesini açın. Projeniz listede yoksa proje klasöründe [bir ajan başlatın](add-an-agent.md), sonra **Projeler** bölümüne yeniden bakın.

- **Bekleyen** açık görevleri içerir. Bir sonraki adımda yapılmasını istediğiniz işleri **Sıradaki** sütununda işaretleyin.
- **Yapılıyor** sütununda bir ajanın üstlendiği işler görünür. **Engellenen** sütununda başka bir görevin tamamlanmasını bekleyenler dahil, henüz ilerleyemeyen işler yer alır.
- **İnceleme** açıksa kararınızı bekleyen raporlar burada görünür. Tamamlanan görevler **Bitti** sütunundadır.

Görevleri sütunların üstündeki satırdan filtreleyip sıralayın. **Sıra** menüsündeki ilk seçenek **Eklenme** olarak görünür. Kartlara öncelik veya özel sıra verdiyseniz bunun yerine **Görev sırası** görünür. **En yeni** ya da **A–Z** sıralamasını da seçebilirsiniz. **Sütunlar** menüsünden **Aşama**, **Ajan** veya birden fazla makinedeki projeler için **Makine** seçeneğini kullanın.

## 2. Görevleri ekleyin

Hub sahibi olarak paylaşılan panoda **Görev ekle** seçeneğine basın. **Başlık** alanına örneğin “--verbose seçeneğini belgele” yazın. **Açıklama**, **Öncelik** ve **Etiketler** isteğe bağlıdır. Panoda en az bir görev varsa **Bağlı olduğu görevler** alanından önce tamamlanması gereken görevi seçebilirsiniz. İlk görevinizi **Bekleyen** sütununa koymak için **Görev ekle** düğmesine basın. Yeni görevi doğrudan **Sıradaki** sütununa eklemek için varsa o sütundaki artı düğmesini kullanın.

**Görev ekle** seçeneği görünmüyorsa sahip olarak bağlandığınızdan emin olun. Tek makinede tutulan panoda görevi o makinedeki bir ajandan eklemesini isteyin. Panoyu makineler arasında paylaşmak için [bir makine ekleyin](add-a-machine.md) ve o makinede aynı [proje kimliğine](../../README.md#get-started) sahip bir çalışma kopyasında ajan başlatın. Her projenin panosu ayrıdır.

Agora araçlarına erişen, çalışır durumdaki bir ajandan da projesine görev eklemesini isteyebilirsiniz. [Ajan başlatma](add-an-agent.md) rehberine bakın. Terminalde veya sohbette ajandan kendi sözlerinizle her adım için bitiş ölçütünü de belirterek işi görevlere ayırmasını isteyin.

```
Split the --verbose work into tasks on the Agora task board, one per step, with what "done" means for each.
```

Ajan, pano aracıyla (`task_create`) görevleri oluşturur. Aynı projedeki ajanlar aynı görevleri görür (`task_list`).

## 3. Bir ajana görev verin

Bekleyen kartlarından birinde **Ajana ver** seçeneğini kullanın. Açılan pencerede bu projede çalışan ve görev alabilen ajanlar listelenir. Birini seçip “Bu görev … adlı ajana verilsin mi?” sorusundaki bilgileri kontrol edin ve **Görevi ver** düğmesine basın. Sunuluyorsa **Bu görev için Yardımcı başlat** veya **Bu görev için yeni bir ajan başlat** seçeneklerini de kullanabilirsiniz. İlk düğmede varsayılan hazır ayarınızın adı görünür. Bu ad **Yardımcı** olmayabilir. Göndermeden önce ajanı ve görevi kontrol edin. **Ajan ekle** seçeneğini görüyorsanız önce projenin bulunduğu bir makineye ajan kurun.

Ajan görevi mesaj olarak alır. Devam eden bir tur varsa mesaj turun sonunda ulaşır. Kart **Yapılıyor** sütununa geçer. Ajan kendi ayarlarını korur. İşlemden önce izin isteyen bir ajan yine size sorar.

Ajan, `task_claim` ile kendisi de görev alabilir. Kart yine **Yapılıyor** sütununa geçer.

### Ajandan başlayarak görev verme

Ajanın penceresinde **Görevler** bölümünü açın. Telefonda ajan ekranının üstündeki **Görevler** seçeneğine dokunun. Ajanın açık görevi yoksa **Panoda bekleyenler** bölümüne bakın. İlgili görevin yanındaki **Ver** seçeneğine basın. Bu görünümde raporları okuyup karara da bağlayabilirsiniz.

### Kart atamadan önce plan sınırlarını denetleme

Hub makinesinde sahip olarak işlem yapın. PROJECT_ID yerine **Çalışma alanları** bölümündeki **Proje kimliği** değerinin tamamını, TASK_ID yerine kartın kimliğini (örneğin `t-1`) kullanın.

1. Projedeki ajanların plan sınırlarını görüp göremediğini ve hangi yönlendirmeleri kullanabileceklerini öğrenmek için `agora quota project PROJECT_ID` çalıştırın.
2. Mevcut ölçümleri karşılaştırmak için `agora quota show --project PROJECT_ID` çalıştırın. Ölçüm yoksa kalan kullanım hakkı bilinmez.
3. Sıralanmış önerileri ve bazı seçeneklerin neden elendiğini görmek için `agora task advice TASK_ID --project PROJECT_ID` çalıştırın. Makinenin kendi panosu için `--board MACHINE` ekleyin. Komut kartı taşımaz.

İki makine aynı planı kullanıyorsa gruplarını `agora quota show` ile denetleyin. Grup atamadan önce aşağıdaki adımları tamamlayın.

- Her makine bağlı olmalı ve paylaşıma izin vermelidir. Böylece paylaşımı açan projelerin üyeleri ve ajanları, diğer projelerin kullanımı dahil makinenin plan kullanımını görebilir. Makine sahibi kabul ediyorsa makinenin politika dosyasında (normalde `~/.agora/data/policy`) `quota.share_to_projects = on` ayarını yapın ve güvenli olduğunda yerel hizmeti yeniden başlatın. Paylaşım varsayılan olarak kapalıdır.
- Hub makinesinde `agora tui` ile sahip olarak oturum açın. Terminalin parmak izini okumak için `v`, çıkmak için `q` tuşuna basın. Her hedef makinede parmak izini `agora node trust --from-hub` çıktısındaki listeyle karşılaştırın. Önerilen tüm cihazları doğrulayamıyorsanız `n` yanıtını verin. Yalnızca eşleşen terminale güvenmek için doğrulanmış parmak izini kullanarak `agora node trust --from-hub --yes --fingerprint FINGERPRINT` çalıştırın.

Varsayılan oturumları gruplamak için aynı grup adıyla her makinede bir kez `agora quota group set MACHINE KIND GROUP` çalıştırın. Örneğin dizüstü bilgisayar için `agora quota group set laptop claude-code team-max` kullanın. Ayrı bir hesap için `--account ID` ekleyin. Bir atamayı geri almak için `agora quota group clear MACHINE KIND` komutuna, kullandıysanız aynı hesap seçeneğini ekleyin. Grup değişiklikleri sahibin imzasını gerektirir.

## 4. İlerlemeyi izleyip görevi tamamlayın

Ajan işi bitirdiğinde `task_complete` ile rapor verir. **İnceleme** açıksa rapor bu sütunda kararınızı bekler. Aksi halde kart, ajan adı, makine ve dal bilgileriyle **Bitti** sütununa geçer.

**Tamamlamadan önce inceleme.** Ajanın özetini ve başvurularını (commit’ler, dosyalar) görmek için karttaki **Raporu oku** seçeneğine basın. **Kabul et** kartı **Bitti** sütununa taşır. **Bekleyenlere geri gönder** seçeneğiyle iade edilen işler normalde **Bekleyen** sütununda kalır. Ancak kendi iade kuralı olan bir akış işi yeniden bir ajana verebilir. İade etmeden önce kararın yanındaki akış notunu okuyun.

Akış başka bir ajandan inceleme istediyse kararınızla birlikte akış bu incelemeyi beklemeyi bırakır. İnceleme görevini zaten üstlenmiş olan ajan görevi tutar. Sonradan gelen rapor kararınızı değiştiremez.

**Paylaşılan panoda** sahip **Proje ayarları → İncelemeyi aç** seçeneğine basıp işlemi onaylayabilir. Hub makinesindeki bir terminalden etkinleştirmek için `agora hub task-review enable PROJECT_ID` çalıştırın. `PROJECT_ID` değerini **Projeler → ilgili proje → Çalışma alanları → Proje kimliği** altında bulabilirsiniz. Varsa ön ekiyle birlikte değerin tamamını kopyalayın.

Kimliği buradan okuyamıyorsanız projede çalışan bir ajandan `workspace_status` çağrısındaki `project` değerini isteyin. Başlatma penceresi **Proje kimliği** bilgisini yalnızca paylaşılan proje kimliği olan klasörlerde gösterir. Bu yüzden her projeyi oradan bulamazsınız. Komut `Review will be used for the shared board of ...` mesajını gösterir ve panoya **İnceleme** sütunu eklenir. `folder:` ile başlayan değer, tek makinede tutulan bir panoyu belirtir. Komut bu değeri reddeder ve kullanmanız gereken politika satırını gösterir.

Tek makinedeki panoda da inceleme kullanılabilir. Yerel inceleme açıksa raporlar zaten **İnceleme** bölümünde bekler. Panonun başlığında onu tutan makine görünür. Makine sahibi bu özelliği hub komutuyla değil, makinenin kendi düğüm politikasında etkinleştirir. [Yerel inceleme kurulumuna](../manual/mesh.md) bakın.

Bağımlılıklar, alt görevler, boşta kalan ajanların işaretli görevleri alması, ajanlar arasında devir, tutulan dosyalar ve terminal kısayolları için [pano kılavuzuna](../manual/board.md) bakın.

### Akış beklerken

Bir adımdaki tüm ajanlar plan sınırına ulaştıysa sıfırlanma saatini karttan veya **Akış** sayfasından kontrol edin. Akış otomatik olarak devam eder. Görevi yeniden vermeniz gerekmez.

Sahip olarak akışı durdurmak için terminal istemcisinde panoyu açın. Seçili kart için `x`, tüm akış için `X` tuşuna basın. Liste açılırsa akışı seçip Enter’a basın. Onaylamak için `y` tuşuna basın.

### Yardımcının işi kabul edildiğinde üst ajana haber verme

İnceleme açık olan paylaşılan panoda hub yöneticisi `agora hub task-review notify-parent PROJECT_ID` çalıştırabilir. İnceleyici bir yardımcının raporunu kabul ettiğinde hub, yardımcıyı başka bir makinede başlatan ajana haber verebilir. Bunun için iki çalışma arasındaki bağlantının doğrulanmış olması gerekir.

## Sorun giderme

| Gördüğünüz durum | Yapılacak işlem |
| --- | --- |
| “Henüz görev yok” veya “Bekleyen bir şey yok.” | Görev ekleyin veya projedeki bir ajandan görev oluşturmasını isteyin (2. adım). Ajanın görevi kendi projesinin panosuna eklenir. |
| Ajan pano aracı olmadığını söylüyor | Bu tür (örneğin **Shell**) Agora araçlarını kullanmaz. Pencereden projede bir kodlama ajanı başlatın. |
| **Ajana ver** listesi boş | Bu projede görev alabilen bir ajan çalışmıyor. **Bu görev için yeni bir ajan başlat** seçeneğini kullanın. |
| Atama reddediliyor | Görev, bitmemiş başka bir görevi bekliyor veya bir ajan görevi zaten almış. |
| **İnceleme** sütunu yok | Hangi panoyu açtığınızı kontrol edin. Paylaşılan panoda 4. adımdaki proje kimliğiyle hub üzerinden incelemeyi açın. Tek makinedeki panoda makinenin sahibi [yerel incelemeyi](../manual/mesh.md) etkinleştirir. Hub komutu paylaşılan panolar içindir. |
