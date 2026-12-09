module M where
f :: a -> a
f = id
{-# SPECIALISE INLINE instance [1] f :: Int -> Int #-}
