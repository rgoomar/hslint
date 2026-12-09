{-# LANGUAGE TemplateHaskell #-}
module M where
$( [d| f :: Num a => a -> a
       {-# SPECIALISE INLINE [~1] f :: Int -> Int #-}
       {-# SPECIALISE NOINLINE f :: Float -> Float #-}
       f x = x |] ) y = 1
