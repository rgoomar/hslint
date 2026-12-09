module M where
f :: a -> a
f = id
{-# SPECIALISE INLINE [1] f :: Int -> Int #-}
{-# SPECIALISE [~2] f :: Char -> Char #-}
z = (1)
