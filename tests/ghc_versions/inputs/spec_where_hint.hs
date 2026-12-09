module M where
f x = g (x) where
  g :: Num a => a -> a
  g = (+ 1)
  {-# SPECIALISE g @Int #-}
