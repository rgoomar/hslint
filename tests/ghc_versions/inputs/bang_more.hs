{-# LANGUAGE GADTs, LinearTypes #-}
module M where
data T1 = T1 !(Maybe Int) ~(Int) {-# UNPACK #-} !(Int) (Int)
data T2 where
  T2 :: !(Maybe Int) -> (Int) -> {-# UNPACK #-} !(Int) -> T2
  T3 :: (Maybe Int) %1 -> (Int) -> T2
data T4 = (Int) :+ !(Maybe Int)
data T5 = T5 { a :: !(Int), b :: (Maybe Int), c, d :: ~(Bool) }
newtype N = N (Int)
f :: !Int -> (Int)
f = undefined
