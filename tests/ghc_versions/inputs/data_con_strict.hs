module M where
data T = T !(Int) {-# UNPACK #-} !Int ~Bool
