{-# LANGUAGE TemplateHaskell #-}
module M where
$( [d| {-# SPECIALISE [~1] f :: Int -> Int, Bool -> Bool #-}
       f x = [~1] |] ) y = 1
