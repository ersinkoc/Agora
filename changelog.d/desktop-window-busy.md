- The Windows desktop app opened right after a killed one no longer ends without a word: while the closing app's WebView2 still holds
  its data, the app waits up to about eight seconds for its window, and if it still cannot open one it says so in a message box (t-4394).
