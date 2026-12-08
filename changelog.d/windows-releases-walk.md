- On Windows, a hub reads its kept releases folder by folder from each folder's own handle and refuses a junction or link anywhere
  beneath the releases folder, as it already did on Linux and macOS; the folders on the way cannot be renamed while a file is opened.
