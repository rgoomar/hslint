module M where
class C a where
  {-# MINIMAL f | (g, h) #-}
  f, g, h :: a
