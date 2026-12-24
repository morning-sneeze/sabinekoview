//! 「適用」のある画面で直している値と、直したかどうかの判定。

/// 画面で直している値。`base` は今の設定の値で、これと違えば変更がある。
pub struct Draft<T> {
    pub value: T,
    base: T,
}

impl<T: Clone + PartialEq> Draft<T> {
    pub fn new(current: T) -> Self {
        Self {
            value: current.clone(),
            base: current,
        }
    }

    /// 画面を開いている間に、別のところで変わった設定に合わせる。
    pub fn follow(&mut self, current: &T) {
        follow(&mut self.value, &mut self.base, current);
    }

    pub fn is_changed(&self) -> bool {
        self.value != self.base
    }
}

/// 直していなければ、画面の値も `current` にする。直していれば、直した値のままにする。
pub fn follow<T: Clone + PartialEq>(value: &mut T, base: &mut T, current: &T) {
    if base != current {
        if value == base {
            value.clone_from(current);
        }
        base.clone_from(current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_differences_from_the_current_value_count() {
        let mut d = Draft::new(1);
        assert!(!d.is_changed());
        d.value = 2;
        assert!(d.is_changed());
        d.value = 1;
        assert!(!d.is_changed());
        // 直していなければ、別のところで変わった値になる。
        d.follow(&5);
        assert_eq!((d.value, d.is_changed()), (5, false));
        // 直していれば、残す。今の値と同じになったら、変更は無い。
        d.value = 6;
        d.follow(&7);
        assert_eq!((d.value, d.is_changed()), (6, true));
        d.follow(&6);
        assert!(!d.is_changed());
        d.follow(&8);
        assert_eq!((d.value, d.is_changed()), (8, false));
    }
}
