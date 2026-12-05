- Plugins now draw in the Linux desktop app and other WebKitGTK windows: the hub writes the plugin frame page's own policy with the
  page's origin, as its header already did, so WebKitGTK no longer refuses the frame's script (t-2295).
