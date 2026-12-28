# Güncelleme ve yeniden başlatma sırasında kısıtlı ajanları çalışır tutma

Ajanları korumalı ortamda çalıştırıyorsanız (makine politikasındaki `sandbox` ve `sandbox.*` satırları), Agora yeniden başlatılırken veya güncellenirken makine bu ajanları çalışır tutabilir. Bunun hangi ajanlar için geçerli olduğu işletim sistemine ve ajan türüne bağlıdır.

## Kimler için ne değişiyor?

- Kısıtlı ajan çalıştırmayan makinelerde **hiçbir şey değişmez**. Varsayılan durumda `sandbox` satırı yoktur.
- Aşağıda **korunur** olarak işaretlenen durumlarda küçük bir yardımcı program (koruyucu), ajanı yeniden başlatma veya güncelleme boyunca çalışır tutar.
- **Bu özelliği etkinleştiren ilk güncelleme, o sırada çalışan kısıtlı ajanları yine de sonlandırır.** Bu ajanlar eski yöntemle başlatılmıştır. Makinenin Sürdür ayarına göre geri gelirler. Yeni koruma yöntemi bir sonraki kısıtlı başlatmadan itibaren kullanılır.
- Kimseye soru sorulmaz. Bu amaçla hiçbir ajan yeniden başlatılmaz ve politika dosyası yeniden yazılmaz.

## Her işletim sisteminde neler korunuyor?

| Sistem | Kısıtlı terminal ajanı | Kısıtlı sohbet ajanı |
|---|---|---|
| Linux | Korunur | Korunur |
| macOS | Korunur | Durur, ardından Sürdür ayarına göre geri gelir |
| Windows | Windows kısıtlaması açık ve koruyucu uyumluysa uygun başlatmalarda korunur | Windows’ta kısıtlı olarak başlatılamaz |

Yerleşik **Shell** bir istisnadır. Kısıtlandığında yerel hizmette çalışır ve hizmetle birlikte durur. Örneğin `agora down` ve ardından `agora` çalıştırdığınızda `agora agent list` eski kısıtlı Shell’i `interrupted` olarak gösterir. Koruyucunun çalışıp çalışmadığını sınamak için terminalde çalışan bir kodlama ajanı kullanın.

Windows’ta 0.3.92 sürümü kısıtlı terminal ajanlarını çalışır tutmaz. Destek 0.3.93 ile başlar. Windows kısıtlaması varsayılan olarak kapalıdır. Etkinleştirmek için yerel hizmetin ortamında `AGORA_WINDOWS_CONFINEMENT=1` gerekir. Kısıtlı terminali çalışır tutmak için ayrıca `sandbox.hold = on` (varsayılan değer) ve uyumlu bir koruyucu gerekir. Koruyucu eskiyse veya oturum bilgisi dosya tanımlayıcısı üzerinden iletilmişse ajanın sorumluluğu yerel hizmette kalabilir. Bu durumda hizmet yeniden başlatıldığında çalışma sonlanır ve Sürdür ayarı uygulanır.

Yeniden başlatmadan sonra yerel hizmet, çalışır tutulan her Windows ajanının kimliğini denetler. Kısıtlamayı doğrulayamazsa süreç mevcut kısıtlamalarıyla çalışmaya devam eder ancak hizmet onu kısıtlanmamış sayar.

Korunan ajan başlangıçtaki kısıtlamalarını sürdürür. Daha dar bir politika ancak sonraki başlatmada uygulanır.

## Linux’ta kısıtlama kapsamı dışında kalanlar

Linux’ta kısıtlama, hatalara karşı koruma sağlar. Ajanın kendi komutları izin verilen klasörlerin dışına yazamaz. Ancak bu sınırları bilerek aşmaya çalışan bir programı engelleyemez. Linux’un 7.1 öncesi sürümleri dosya olarak bulunan bir sokete bağlantıyı reddedemez. Agora, daha yeni çekirdeklerdeki bu yetkiyi henüz kullanmaz. Dolayısıyla bir program, kullanıcı hesabınızla çalışan systemd veya docker gibi bir hizmetten kısıtlı ortamın dışında bir program başlatmasını isteyebilir. Bu durum hem `sandbox = worktree` hem de `sandbox = worktree-offline` için geçerlidir. 22 Aralık 2026’da Ubuntu üzerinde Linux 7.0 ile yapılan denemede, her iki ayarda da kısıtlı ajan kullanıcının systemd hizmeti üzerinden hiçbir işlem yapmayan bir program başlatabildi.

Güvenmediğiniz işler için ayrı bir makine veya hesap kullanın. Kısıtlama etkinken `agora doctor` çıktısında “unix sockets” ifadesini arayın. Bu bölüm, makinenin hangi bağlantıları kısıtlayabildiğini gösterir.

## Geri alma

1. Makinenin veri klasöründeki `policy` dosyasına şu satırı ekleyin.

   ```
   sandbox.hold = off
   ```
2. Yerel hizmeti yeniden başlatın. Önce `agora down`, ardından `agora` çalıştırın veya oturum açılışında başlayan hizmeti yeniden başlatın.

Politika, yerel hizmet başlarken okunur. Yalnızca `on` ve `off` geçerlidir. Diğer tüm değerler (`ON`, `true` veya yazım hatası) `off` sayılır. `agora doctor` bunları tanınmayan satır olarak listeler. Yazım hatası yüzünden istediğinizden fazla ajan çalışır tutulmaz.

Koruyucunun zaten çalışır tuttuğu ajanlar çalışmaya devam eder. Yeni yerel hizmet bunları yine kısıtlı olarak devralır. Sonlandırmak için ajanları durdurun veya `agora down --agents` çalıştırın.

## Sonucu denetleme

Linux ve macOS’ta ajanların çalıştığı makinede `agora doctor` çalıştırın. Koruyucuyla ilgili kontroller yalnızca kısıtlama etkinse görünür. Varsayılan `sandbox` değeri `off` olduğunda veya Windows’ta bu satırlar görünmez.

- “Confined agents start through this machine's agent keeper” korumanın açık olduğunu gösterir.
- “Confined agents start in the local service” korumanın kapalı olduğunu gösterir. `sandbox.hold` satırını ve makinenin anlayamadığı politika satırlarıyla ilgili uyarıları kontrol edin.
- “The agent keeper running now” uyarısı eski koruyucunun bu başlatmaları henüz desteklemediğini bildirir. Kısıtlı başlatmayı reddeden bir Mac koruyucusu da buna dahildir. Uyarı yalnızca eski koruyucunun yanında yenisi başlatılamıyorsa (veri klasörünün yolu çok uzunsa) görünür. Ajanların işini bitirmesini bekleyin. Hepsini durdurabiliyorsanız `agora down --agents`, ardından `agora` çalıştırın.
