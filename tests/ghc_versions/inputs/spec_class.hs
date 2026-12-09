module M where
class C a where
  m :: a -> a
instance C Int where
  {-# SPECIALISE instance C Int #-}
  m = id
f x = g x where
  g :: Num a => a -> a
  g = (+ 1)
  {-# SPECIALISE g :: Int -> Int #-}
