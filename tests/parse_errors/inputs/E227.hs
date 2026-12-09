module M where
data T = A
  | {-# UNPACK #-} !Doub forall le
