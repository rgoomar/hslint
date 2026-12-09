{-# LANGUAGE BangPatterns #-}; foo = 1 where g (Just !True) = Nothing
